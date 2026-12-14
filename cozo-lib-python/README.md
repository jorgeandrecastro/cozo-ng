# Cozo-NG Python bindings

[![PyPI](https://img.shields.io/pypi/v/cozo-ng)](https://pypi.org/project/cozo-ng/)

Native Python bindings for the independent [Cozo-NG](https://github.com/jorgeandrecastro/cozo-ng)
embedded graph and vector database.

| | |
|---|---|
| Rust crate | `cozo-ng-python` (`0.19.0`) |
| Python distribution | `cozo-ng` |
| Python module | `cozo_embedded` |
| Engine | Cozo-NG `0.18.0` |
| Python | 3.9+ (stable ABI, `abi3-py39`) |

See the [crate changelog](https://github.com/jorgeandrecastro/cozo-ng/blob/main/cozo-lib-python/CHANGELOG.md).

`0.19.0` keeps the Cozo-NG `0.18.0` engine and adds context managers, typed
exceptions (`CozoError`, `DatabaseClosedError`), default arguments,
`PathLike`/dict constructor options, and `uuid`/`set`/`memoryview`/NumPy
conversions. One breaking change: fixed-rule callbacks now receive full
named-rows dicts (headers included) instead of bare row lists as inputs.

## ⚠️ Compatibility

`cozo-ng` and the upstream [`cozo_embedded`](https://pypi.org/project/cozo_embedded/)
package both provide the `cozo_embedded` module. Do not install both in the
same environment.

## Installation

```sh
python -m pip install cozo-ng
```

The distribution name (`cozo-ng`) differs from the module name (`cozo_embedded`).
The published wheels are built with SQLite, RocksDB, graph algorithms and the
engine's request utilities (`compact` + `storage-rocksdb`).

## Quick start

```python
from cozo_embedded import CozoDbPy

with CozoDbPy() as db:  # in-memory database; engine/path/options are optional
    result = db.run_script("?[x] <- [[1], [2]]")
    print(result["headers"], result["rows"])
```

`CozoDbPy(engine="mem", path=None, options=None)` accepts a `pathlib.Path`
(or any `os.PathLike`) path and `options` as a JSON string, a dict, or `None`.

## API overview

### `CozoDbPy(engine, path, options)`

| Method | Description |
|---|---|
| `run_script(query, params=None, immutable=False)` | Runs a script and returns `{"headers", "rows", "next"}`. |
| `multi_transact(write)` | Opens a multi-statement transaction (`CozoDbMulTx`). |
| `register_callback(rel, callback, capacity=None)` | Calls `callback(op, new_rows, old_rows)` on relation changes. `capacity` bounds the pending-event queue. Returns an id. |
| `unregister_callback(id)` | Removes a callback (and joins its thread). Returns `False` if closed or unknown. |
| `register_fixed_rule(name, arity, callback)` | Registers a Python fixed rule: `callback(inputs, options)`. `inputs` are full named-rows dicts (`headers` included). The callback may return rows, a `(headers, rows)` tuple, or a named-rows dict. |
| `unregister_fixed_rule(name)` / `get_fixed_rules()` / `list_fixed_rules()` | Removes a fixed rule / lists registered fixed-rule names. |
| `export_relations(relations)` / `import_relations(data)` | Export or import relations as named rows. |
| `backup(path)` / `restore(path)` / `import_from_backup(path, relations)` | Backup and restore. `path` accepts `str` or `os.PathLike`. |
| `close()` | Closes the database. Returns `True` if it was open. |
| `closed` (property) | Whether the database has been closed. |

`CozoDbPy` is a context manager: leaving the `with` block closes the
database. Once closed, every method except `unregister_callback` and `close`
raises `DatabaseClosedError` (a subclass of `CozoError`).

### `CozoDbMulTx`

`run_script(query, params=None)`, `commit()`, `abort()`. Also a context
manager: commits on clean exit, aborts if the block raises.

### Module functions

- `eval_expressions(query, params=None, bindings=None)`: evaluates an expression.
- `variables(query, params=None)`: returns the set of variables used by a query.
- `CozoError`, `DatabaseClosedError`: exception types (see Errors).
- `__version__`: binding version.

## Type mapping

| Python | Cozo |
|---|---|
| `None` | `Null` |
| `bool` | `Bool` |
| `int` | `Int` (signed 64-bit) |
| `float` | `Float` |
| `str` | `String` |
| `bytes`, `bytearray`, `memoryview` | `Bytes` |
| `list`, `tuple` | `List` |
| `set`, `frozenset` | `Set` |
| `dict` (string keys only) | `Json` |
| `uuid.UUID` | `Uuid` |
| 1-D float NumPy array / `array.array('d'/'f')` | `Vec` |
| other NumPy arrays | `List` (via `tolist()`) |

- Integers outside the signed 64-bit range raise `ValueError`.
- Unsupported types and non-string dict keys raise `TypeError`.
- On the way back, UUIDs and regexes are returned as `str`, validities as
  `[timestamp, is_assert]`, sets as lists, and vectors as lists of floats.

## Errors

All binding errors derive from `CozoError`. Query errors carry the decoded
JSON diagnostics as their first argument (`e.args[0]`), also available as
`e.diagnostics`, with `e.display` and `e.query` convenience attributes.
Operations on a closed database raise `DatabaseClosedError`. Other errors
(I/O, backup) carry a plain text message.

## Examples

### Transactions

```python
from cozo_embedded import CozoDbPy

with CozoDbPy() as db, db.multi_transact(True) as tx:
    tx.run_script(":create t {id: Int => v: String}")
    tx.run_script("?[id, v] <- [[1, 'a']] :put t {id => v}")
# committed on clean exit; an exception inside the block aborts instead
```

### Callbacks

Callbacks run on a dedicated thread. An exception raised in a callback is
printed with its traceback and does not stop the listener.

```python
cb_id = db.register_callback("t", lambda op, new, old: print(op, new, old))
db.run_script("?[id, v] <- [[2, 'b']] :put t {id => v}", {}, False)
db.unregister_callback(cb_id)
```

### Fixed rules

```python
def double(inputs, options):
    # inputs are full named-rows dicts, headers included
    return {"headers": ["y"], "rows": [[row[0] * 2] for row in inputs[0]["rows"]]}

db.register_fixed_rule("Double", 1, double)
db.run_script("?[y] <~ Double(*t[id, v])", immutable=True)
```

Returning a bare list of rows (legacy form) also works; the first input's
headers are then used.

### Error handling

```python
from cozo_embedded import CozoError

try:
    db.run_script("?[x] <- bad", immutable=True)
except CozoError as e:
    print(e.args[0])     # decoded JSON diagnostics
    print(e.diagnostics) # same payload
    print(e.display)     # human-readable rendering
    print(e.query)       # the offending script
```

## Building from source

Requirements: a Rust toolchain (1.85 or newer, edition 2024), the native build
requirements for RocksDB, and [maturin](https://github.com/PyO3/maturin).
From the repository root:

```sh
cd cozo-lib-python

# Local development (installs into the active virtualenv)
maturin develop --release -F compact -F storage-rocksdb

# Distributable wheel
maturin build --release -F compact -F storage-rocksdb
```

See the maturin documentation for [development](https://www.maturin.rs/develop.html)
and [building](https://www.maturin.rs/distribution.html).

## PyPI release workflow

The [PyPI Release workflow](https://github.com/jorgeandrecastro/cozo-ng/blob/main/.github/workflows/pypi.yaml)
runs on pushes to `main` or `master`, pushes of tags matching `v*`, and manual
dispatch. Its Linux, Windows and macOS jobs use maturin to build wheels with
`compact` and `storage-rocksdb`; Linux also produces a source distribution and
macOS requests universal2 wheels. Each job uploads its output as a GitHub
Actions artifact.

The PyPI upload job runs only for a tag ref, after all three build jobs succeed.
It downloads their artifacts and uploads them with `--skip-existing`, using the
repository secret `PYPI_API_TOKEN`. Configure that secret with a token
authorized to publish the `cozo-ng` project before triggering a tag release.
The workflow uses the version declared in the Rust crate; make sure it matches
the intended release before tagging.

## Upstream packages

Cozo-NG is an independent continuation of CozoDB. The upstream
[`cozo_embedded`](https://pypi.org/project/cozo_embedded/) distribution and
[PyCozo](https://github.com/cozodb/pycozo) are separate projects, not Cozo-NG
releases. This distribution keeps `cozo_embedded` as its module name.