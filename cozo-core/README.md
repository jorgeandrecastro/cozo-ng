# Cozo-NG Rust core (`cozo-ng`)

[![Crates.io](https://img.shields.io/crates/v/cozo-ng)](https://crates.io/crates/cozo-ng)
[![docs.rs](https://img.shields.io/docsrs/cozo-ng?label=docs.rs)](https://docs.rs/cozo-ng)
[![CI](https://img.shields.io/github/actions/workflow/status/jorgeandrecastro/cozo-ng/build.yml?branch=main&label=CI)](https://github.com/jorgeandrecastro/cozo-ng/actions/workflows/build.yml)
[![License: MPL-2.0](https://img.shields.io/github/license/jorgeandrecastro/cozo-ng)](https://github.com/jorgeandrecastro/cozo-ng/blob/main/LICENSE.txt)

**An embedded, transactional database for Rust that unifies relational data, Datalog knowledge graphs and HNSW vector search in a single in-process engine.**

Cozo-NG is built for local-first applications, AI agents and GraphRAG systems: one library, one query language, no separate database service to deploy or operate.

Cozo-NG is an independent, community-maintained continuation of CozoDB `0.7.6`, with a Rust-first direction. The Rust engine in this crate is the primary supported and maintained part of the project. Language bindings are community-driven, and contributions to build, document and maintain them are welcome.

## Highlights

- **Embedded and transactional.** Runs in-process with MVCC transactions. No server required.
- **Datalog knowledge graphs.** Express recursive, multi-hop relationships as composable queries, with built-in graph algorithms.
- **Vector search.** HNSW indexing alongside structured relational and graph data, queried from the same script.
- **Full-text search.** Built-in FTS for hybrid retrieval workflows.
- **Time travel.** Query historical states of a relation using `Validity` columns.
- **Pluggable storage.** In-memory, SQLite or RocksDB, selected through Cargo features.
- **Rust-native.** Use the library directly from Rust. The standalone server (also available as a [Docker image](https://github.com/jorgeandrecastro/cozo-ng/blob/main/README.md#run-with-docker)) and non-Rust bindings are additional integration options.

## Installation

The published package is named `cozo-ng`, while the Rust library name remains `cozo`. Existing code can keep using `use cozo::*`:

```toml
[dependencies]
cozo = { package = "cozo-ng", version = "0.19" }
```

Requires a Rust toolchain that supports the 2024 edition (Rust 1.85 or later).

## Quick start

```rust
use cozo::*;

fn main() -> miette::Result<()> {
    // In-memory database. Use "sqlite" or "rocksdb" (with their features) for persistence.
    let db = DbInstance::new("mem", "", Default::default())?;

    db.run_script(
        ":create person {id: Int => name: String}",
        Default::default(),
        ScriptMutability::Mutable,
    )?;
    db.run_script(
        "?[id, name] <- [[1, 'Ada'], [2, 'Grace']] :put person {id => name}",
        Default::default(),
        ScriptMutability::Mutable,
    )?;

    let rows = db.run_script(
        "?[name] := *person{id, name}, id > 1",
        Default::default(),
        ScriptMutability::Immutable,
    )?;
    println!("{:?}", rows.rows);
    Ok(())
}
```

For the query language itself (CozoScript), see the [CozoDB documentation](https://docs.cozodb.org). For examples, feature selection and storage details, see the [main README](https://github.com/jorgeandrecastro/cozo-ng/blob/main/README.md), the [CLI guide](https://github.com/jorgeandrecastro/cozo-ng/blob/main/cozo-cli/README.md) and the [API documentation](https://docs.rs/cozo-ng).

## Storage backends

| Backend | Cargo feature | Concurrency | Notes |
|---|---|---|---|
| In-memory | always available | single process | Not persistent. |
| SQLite | `storage-sqlite` (default) | concurrent readers, single writer | Easy to compile, very low resource usage. Backup file format for non-RocksDB engines. |
| RocksDB | `storage-rocksdb` | high | Best performance under concurrency; longer compile times and higher resource usage. Native checkpoint backups. |
| Sled, TiKV | `storage-sled`, `storage-tikv` | – | Experimental. No time travel. |

### SQLite tuning

`new_cozo_sqlite(path)` keeps the historical durability behaviour. To tune the backend, use `new_cozo_sqlite_with_options`:

```rust
use cozo::{new_cozo_sqlite_with_options, SqliteOptions};

let db = new_cozo_sqlite_with_options(
    "data.db",
    SqliteOptions {
        wal: true,                  // write-ahead log
        synchronous_normal: true,   // fewer fsyncs
        cache_size_kib: Some(32_768), // per connection
        ..Default::default()
    },
)?;
```

| Option | Default | Effect |
|---|---|---|
| `without_rowid` | `true` | Single clustered B-tree for the key/value table. Applies to newly created files only; existing files are untouched. |
| `wal` | `false` | `journal_mode=WAL`. A valid backup then includes the `-wal` and `-shm` files. |
| `synchronous_normal` | `false` | With WAL, survives an application crash, but the latest commits may be lost on power failure. |
| `cache_size_kib` | `None` | Page cache size, per pooled connection. |

### RocksDB tuning

The shared block cache defaults to 512 MiB and can be overridden with the `COZO_ROCKSDB_CACHE_MB` environment variable. RocksDB options can also be fine-tuned through an `options` file placed in the database directory.

## Cargo features

| Feature | Description |
|---|---|
| `compact` (default) | Enables `minimal`, `requests` and `graph-algo`. |
| `minimal` | SQLite backend with the bundled SQLite sources. |
| `graph-algo` | Built-in graph algorithms. |
| `requests` | Lets queries fetch data over HTTP. Enable only if needed. |
| `storage-rocksdb` | RocksDB backend. |
| `jemalloc` | jemalloc as global allocator; benchmark for your workload. |
| `wasm` | Polyfills for the WASM target. |

## Crate architecture

This tree describes the Rust core crate only. Language bindings and application integrations live in separate workspace crates and are intentionally not part of this overview.

```text
cozo-core/
├── src/
│   ├── lib.rs             # Public Rust API and database entry points
│   ├── cozoscript.pest    # CozoScript grammar
│   ├── data/              # Values, expressions, relations, functions, aggregates
│   ├── parse/             # Query, schema, expression, and command parsing
│   │   └── query/         # Query atoms and rule parsing
│   ├── query/             # Query planning, compilation, optimization, evaluation
│   │   ├── ra/            # Relational algebra operators, joins, and scans
│   │   └── stored/        # Stored-relation operations, indexes, triggers, write flags
│   ├── runtime/           # Database runtime, transactions, indexes, execution
│   │   ├── db/            # Database operations, execution, backup, and import/export
│   │   ├── hnsw/          # HNSW insertion, search, and removal
│   │   └── relation/      # Relation operations and index creation
│   ├── fixed_rule/        # Built-in graph algorithms and query utilities
│   ├── fts/               # Full-text search
│   ├── storage/           # Memory and persistent storage backends
│   └── utils.rs           # Shared core utilities
├── tests/                 # Integration tests for the Rust engine
├── benches/               # Benchmarks (pokec, wiki_pagerank, time_travel, stored_write)
├── Cargo.toml             # Crate metadata, dependencies, and features
├── README.md
└── CHANGELOG.md
```

The main execution path is `parse/` → `query/` → `runtime/` → `storage/`. `data/` provides the shared representations used throughout that path, while `fixed_rule/` and `fts/` supply graph and full-text search capabilities.

## Testing

```sh
cargo test -p cozo-ng
cargo test -p cozo-ng --features storage-sqlite --test sqlite_regression
cargo test -p cozo-ng --features storage-rocksdb
```

## Benchmarks

The benchmarks use Rust's unstable `test` framework and are excluded from stable builds by default. Enable them explicitly with a nightly toolchain. The `nightly-benchmarks` feature must not be enabled with a stable compiler.

```sh
cargo +nightly bench -p cozo-ng --features nightly-benchmarks --bench pokec
cargo +nightly bench -p cozo-ng --features nightly-benchmarks --bench wiki_pagerank
cargo +nightly bench -p cozo-ng --features nightly-benchmarks,storage-rocksdb --bench time_travel
cargo +nightly bench -p cozo-ng --features nightly-benchmarks --bench stored_write
```

| Benchmark | Requirements | What it measures |
|---|---|---|
| `pokec` | `COZO_BENCH_POKEC_DIR`, `COZO_BENCH_POKEC_BATCH` (dataset directory) | Graph workload on the Pokec dataset. |
| `wiki_pagerank` | `COZO_BENCH_WIKI_DIR` (dataset directory) | PageRank on Wikipedia data. |
| `time_travel` | `storage-rocksdb`; creates a RocksDB database in the current directory | Time-travel queries. |
| `stored_write` | none (self-contained, in-memory backend) | `:put`, `:update`, `:rm`, full-text and HNSW writes, with and without secondary indices. |

## Release notes

Version `0.19.0` adds `run_script_with_options`, prepared scripts, row iteration and paged relation scans, `::stats`/`Db::stats`, structured errors (`CozoErrorInfo`), and native RocksDB checkpoint backups. Version `0.18.0` aligned the engine with the unified workspace release and the RocksDB 9.11.2 adapter, while preserving the public query API. Version `0.15.0` added `SqliteOptions` and `new_cozo_sqlite_with_options` and hardened the SQLite backend. Version `0.14.0` added configurable shared RocksDB block cache sizing and atomic write batches. See the [changelog](https://github.com/jorgeandrecastro/cozo-ng/blob/main/cozo-core/CHANGELOG.md) for details.

## Contributing

Issues and pull requests are welcome, in particular for language bindings. See the [Cozo-NG repository](https://github.com/jorgeandrecastro/cozo-ng) for project status and contribution information.

## License

Licensed under the [Mozilla Public License 2.0](https://github.com/jorgeandrecastro/cozo-ng/blob/main/LICENSE.txt).