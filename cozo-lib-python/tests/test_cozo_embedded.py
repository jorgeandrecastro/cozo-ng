import threading
import uuid as uuid_module
from array import array

import pytest

import cozo_embedded
from cozo_embedded import (
    CozoDbPy,
    CozoError,
    DatabaseClosedError,
    eval_expressions,
    variables,
)


@pytest.fixture
def db():
    with CozoDbPy() as conn:
        yield conn


def relation_names(db):
    res = db.run_script("::relations", immutable=True)
    return {row[0] for row in res["rows"]}


# --- constructor / lifecycle -------------------------------------------------


def test_module_surface():
    assert isinstance(cozo_embedded.__version__, str)
    assert cozo_embedded.__version__
    assert issubclass(DatabaseClosedError, CozoError)
    assert issubclass(CozoError, Exception)


def test_constructor_defaults_and_legacy_forms():
    with CozoDbPy() as conn:  # all defaults: in-memory
        assert not conn.closed
        assert "open" in repr(conn)
    assert conn.closed

    with CozoDbPy("mem", "", "{}") as conn:  # legacy positional form
        assert conn.run_script("?[x] <- [[1]]", {}, False)["rows"] == [[1]]

    with CozoDbPy(engine="mem", path="", options={}) as conn:  # dict options
        assert conn.run_script("?[x] <- [[2]]")["rows"] == [[2]]


def test_context_manager_closes_and_closed_raises(db):
    db.close()
    assert db.closed
    assert "closed" in repr(db)
    assert db.close() is False  # idempotent-ish, reports already closed
    with pytest.raises(DatabaseClosedError):
        db.run_script("?[x] <- [[1]]")
    with pytest.raises(CozoError):  # subclass relationship
        db.run_script("?[x] <- [[1]]")
    assert db.unregister_callback(12345) is False  # does not raise when closed


def test_sqlite_pathlike_path_and_dict_options(tmp_path):
    path = tmp_path / "cozo.sqlite3"
    try:
        conn = CozoDbPy("sqlite", path, {})
    except CozoError:
        pytest.skip("sqlite engine not compiled into this build")
    with conn:
        conn.run_script(":create t {id: Int => v: String}")
        conn.run_script("?[id, v] <- [[1, 'a']] :put t {id => v}")
        assert conn.run_script("?[id, v] := *t{id, v}", immutable=True)["rows"] == [[1, "a"]]


# --- run_script / errors ------------------------------------------------------


def test_run_script_defaults(db):
    res = db.run_script("?[x] <- [[1], [2]]")
    assert res["headers"] == ["x"]
    assert res["rows"] == [[1], [2]]
    # explicit legacy form still works
    assert db.run_script("?[x] <- [[3]]", {}, True)["rows"] == [[3]]


def test_query_error_attributes(db):
    script = "?[x] <- [[1]] :put nosuch_relation {x}"
    with pytest.raises(CozoError) as excinfo:
        db.run_script(script)
    err = excinfo.value
    assert err.args[0] == err.diagnostics
    assert isinstance(err.diagnostics, dict)
    assert err.query == script
    assert isinstance(err.display, str) and err.display


def test_module_functions_defaults():
    assert eval_expressions("1 + 2") == 3
    assert "y" in variables("$x + y", {"x": 1})


# --- type conversions ---------------------------------------------------------


def test_uuid_roundtrip(db):
    value = uuid_module.UUID("12345678-1234-5678-1234-567812345678")
    db.run_script(":create t {id: Uuid => v: Int}")
    db.run_script("?[id, v] <- [[$u, 1]] :put t {id => v}", {"u": value})
    res = db.run_script("?[id, v] := *t{id, v}", immutable=True)
    assert res["rows"] == [[str(value), 1]]
    # also via expression params
    assert eval_expressions("$u", {"u": value}) == str(value)


def test_set_and_frozenset_params():
    assert eval_expressions("$x", {"x": {3, 1, 2}}) == [1, 2, 3]
    assert eval_expressions("$x", {"x": frozenset({"a", "b"})}) == ["a", "b"]


def test_memoryview_param():
    assert eval_expressions("$x", {"x": memoryview(b"abc")}) == b"abc"


def test_non_string_dict_keys_rejected(db):
    with pytest.raises(TypeError):
        db.run_script("?[x] <- [$x]", {"x": {1: "a"}})


def test_array_array_param():
    res = eval_expressions("$x", {"x": array("d", [1.5, 2.5])})
    assert res == [1.5, 2.5]
    res = eval_expressions("$x", {"x": array("l", [1, 2])})
    assert res == [1, 2]


def test_numpy_params():
    np = pytest.importorskip("numpy")
    assert eval_expressions("$x", {"x": np.array([1.5, 2.5], dtype=np.float64)}) == [1.5, 2.5]
    assert eval_expressions("$x", {"x": np.array([1, 2], dtype=np.int64)}) == [1, 2]
    assert eval_expressions("$x", {"x": np.array([[1.0, 2.0], [3.0, 4.0]])}) == [[1.0, 2.0], [3.0, 4.0]]


# --- transactions -------------------------------------------------------------


def test_multi_transact_context_commit(db):
    with db.multi_transact(True) as tx:
        assert repr(tx) == "<CozoDbMulTx>"
        tx.run_script(":create t {id: Int => v: String}")
        tx.run_script("?[id, v] <- [[1, 'a']] :put t {id => v}")
    assert "t" in relation_names(db)
    assert db.run_script("?[id, v] := *t{id, v}", immutable=True)["rows"] == [[1, "a"]]


def test_multi_transact_context_abort_on_exception(db):
    with pytest.raises(RuntimeError):
        with db.multi_transact(True) as tx:
            tx.run_script(":create t2 {id: Int}")
            raise RuntimeError("boom")
    assert "t2" not in relation_names(db)


def test_multi_transact_explicit_commit_abort(db):
    tx = db.multi_transact(True)
    tx.run_script(":create t {id: Int}")
    tx.abort()
    assert "t" not in relation_names(db)

    tx = db.multi_transact(True)
    tx.run_script(":create t {id: Int}")
    tx.commit()
    assert "t" in relation_names(db)


# --- callbacks ----------------------------------------------------------------


def test_callback_with_capacity(db):
    db.run_script(":create t {id: Int => v: String}")
    seen = []
    fired = threading.Event()

    def callback(op, new_rows, old_rows):
        seen.append((op, new_rows, old_rows))
        fired.set()

    cb_id = db.register_callback("t", callback, capacity=4)
    try:
        db.run_script("?[id, v] <- [[1, 'a']] :put t {id => v}")
        assert fired.wait(timeout=10), "callback was not invoked"
        assert seen[0][0] == "Put"
        assert seen[0][1] == [[1, "a"]]
    finally:
        assert db.unregister_callback(cb_id) is True
    assert db.unregister_callback(cb_id) is False


def test_register_callback_requires_callable(db):
    with pytest.raises(TypeError):
        db.register_callback("t", 42)


# --- fixed rules --------------------------------------------------------------


def make_t(db):
    db.run_script(":create t {id: Int => v: String}")
    db.run_script("?[id, v] <- [[1, 'a'], [2, 'b']] :put t {id => v}")


def test_fixed_rule_receives_headers_and_dict_return(db):
    make_t(db)
    seen_headers = []

    def double(inputs, options):
        seen_headers.append(list(inputs[0]["headers"]))
        return {"headers": ["y"], "rows": [[r[0] * 2] for r in inputs[0]["rows"]]}

    db.register_fixed_rule("Double", 1, double)
    try:
        assert "Double" in db.get_fixed_rules()
        assert "Double" in db.list_fixed_rules()
        res = db.run_script("?[y] <~ Double(*t[id, v])", immutable=True)
        assert sorted(res["rows"]) == [[2], [4]]
        assert seen_headers == [["id", "v"]]
    finally:
        assert db.unregister_fixed_rule("Double") is True
    assert "Double" not in db.get_fixed_rules()


def test_fixed_rule_legacy_bare_rows_return(db):
    make_t(db)

    def double(inputs, options):
        return [[r[0] * 2] for r in inputs[0]["rows"]]

    db.register_fixed_rule("DoubleLegacy", 1, double)
    res = db.run_script("?[y] <~ DoubleLegacy(*t[id, v])", immutable=True)
    assert sorted(res["rows"]) == [[2], [4]]


def test_fixed_rule_tuple_return(db):
    make_t(db)

    def plus_one(inputs, options):
        return (["y"], [[r[0] + 1] for r in inputs[0]["rows"]])

    db.register_fixed_rule("PlusOne", 1, plus_one)
    res = db.run_script("?[y] <~ PlusOne(*t[id, v])", immutable=True)
    assert sorted(res["rows"]) == [[2], [3]]


# --- backup / export ------------------------------------------------------------


def test_backup_restore_pathlike(db, tmp_path):
    make_t(db)
    backup_path = tmp_path / "backup.sqlite3"
    db.backup(backup_path)

    with CozoDbPy() as other:
        other.restore(backup_path)
        assert other.run_script("?[id, v] := *t{id, v}", immutable=True)["rows"] == [
            [1, "a"],
            [2, "b"],
        ]


def test_export_import_relations(db):
    make_t(db)
    data = db.export_relations(["t"])
    assert data["t"]["headers"] == ["id", "v"]

    with CozoDbPy() as other:
        other.run_script(":create t {id: Int => v: String}")
        other.import_relations(data)
        assert sorted(other.run_script("?[id, v] := *t{id, v}", immutable=True)["rows"]) == [
            [1, "a"],
            [2, "b"],
        ]
