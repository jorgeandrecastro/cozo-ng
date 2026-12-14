# Cozo-NG Python bindings

[![PyPI](https://img.shields.io/pypi/v/cozo-ng)](https://pypi.org/project/cozo-ng/)

Native Python bindings for the embedded [Cozo-NG](https://github.com/jorgeandrecastro/cozo-ng)
graph and vector database. This release: crate `cozo-ng-python` **0.19.0**
(engine Cozo-NG 0.18.0, Python 3.9+). See the [changelog](https://github.com/jorgeandrecastro/cozo-ng/blob/main/cozo-lib-python/CHANGELOG.md).

> The distribution is `cozo-ng`, the module is `cozo_embedded`. Don't share an
> environment with the upstream `cozo_embedded` package: same module name.

## Install

```sh
python -m pip install cozo-ng
```

Published wheels include SQLite + RocksDB storage, graph algorithms and
request utilities.

## Quick start

```python
from cozo_embedded import CozoDbPy

with CozoDbPy() as db:  # in-memory by default; closes on exit
    with db.multi_transact(True) as tx:  # commits on exit, aborts on error
        tx.run_script(":create t {id: Int => v: String}")
        tx.run_script("?[id, v] <- [[1, 'a']] :put t {id => v}")

    result = db.run_script("?[id, v] := *t{id, v}", immutable=True)
    print(result["headers"], result["rows"])  # ['id', 'v'] [[1, 'a']]
```

`CozoDbPy(engine="mem", path=None, options=None)` — `path` takes `str` or
`os.PathLike`, `options` a JSON string, a dict, or `None`.

## API

| | |
|---|---|
| `run_script(query, params=None, immutable=False)` | → `{"headers", "rows", "next"}` |
| `multi_transact(write)` | transaction (`CozoDbMulTx`, context manager) |
| `register_callback(rel, cb, capacity=None)` / `unregister_callback(id)` | change notifications on a thread |
| `register_fixed_rule(name, arity, cb)` / `unregister_fixed_rule(name)` | Python fixed rules (below) |
| `get_fixed_rules()` / `list_fixed_rules()` | registered rule names |
| `export_relations([...])` / `import_relations({...})` | named-rows in/out |
| `backup(path)` / `restore(path)` / `import_from_backup(path, [...])` | |
| `close()`, `closed` | |

Module functions: `eval_expressions(query, params=None, bindings=None)`,
`variables(query, params=None)`, `__version__`.

**Fixed rules** receive full named-rows dicts (headers included) and may
return rows, a `(headers, rows)` tuple, or a named-rows dict:

```python
def double(inputs, options):
    return {"headers": ["y"], "rows": [[r[0] * 2] for r in inputs[0]["rows"]]}

db.register_fixed_rule("Double", 1, double)
db.run_script("?[y] <~ Double(*t[id, v])", immutable=True)
```

## Types & errors

`None`/`bool`/`int` (i64)/`float`/`str`/`bytes` (+`bytearray`, `memoryview`),
`list`/`tuple`, `set`/`frozenset`, `dict` (string keys only → `Json`),
`uuid.UUID`, NumPy arrays (1-D float → vector, others via `tolist()`),
`array.array`. Back: UUID/regex → `str`, validity → `[timestamp, is_assert]`,
vectors/sets → lists. Out-of-range ints raise `ValueError`, unsupported
types `TypeError`.

Errors derive from `CozoError`: `e.args[0]` is the decoded JSON diagnostics,
also as `e.diagnostics`, plus `e.display` / `e.query`. Using a closed
database raises `DatabaseClosedError`.

## Build from source

Needs Rust 1.85+ and [maturin](https://github.com/PyO3/maturin):

```sh
cd cozo-lib-python
maturin develop --release -F compact -F storage-rocksdb  # into active venv
```

Cozo-NG is an independent continuation of CozoDB.
