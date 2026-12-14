# Changelog

Release notes for the `cozo-ng` engine crate. Cozo-NG is an independent,
community-maintained continuation of CozoDB; these are Cozo-NG releases, not
upstream CozoDB releases. The package is `cozo-ng`, while the Rust library
remains `cozo`.

## 0.19.0

### Added

- `run_script_with_options` (on `Db` and `DbInstance`): caller-provided
  `QueryOutOptions` (limit, offset, timeout, sleep, sorters) overriding
  `:limit`-style script options, plus `run_script_read_only` on `DbInstance`.
- Prepared scripts: `prepare_script` / `run_prepared` with the new
  `PreparedScript` type parse once and execute repeatedly (parameters and
  fixed rules are captured at prepare time).
- Iteration helpers: `run_script_iter` (flattened row iterator over all
  result sets) and `scan_relation_chunk` (paged stored-relation scans in
  export order, without materializing the whole relation in the caller).
- Statistics: `Db::stats` / `DbInstance::stats`, `StorageStats` with a
  `Storage::stats` trait method (cheap counts for mem/SQLite, `None` where
  counting would need a full scan), and a `::stats` sys-op.
- Structured errors: `CozoErrorInfo` + `format_error_info`, and
  `DbInstance::run_script_structured` returning the stable diagnostic
  `code`, `message`, `display` and `severity` without parsing JSON.
- RocksDB native checkpoint backup: `backup_db` on RocksDB writes a
  checkpoint directory (openable directly as a new database) via the new
  `cozorocks::RocksDb::checkpoint`; `restore_backup` on a checkpoint path
  now explains this instead of failing obscurely.
- Stable criterion benchmark `stored_write_criterion` (the nightly
  `test`-based benches remain), new `new_apis`/`fuzz_lite` integration tests,
  and a CI features matrix (RocksDB tests, sled/TiKV/newrocksdb checks,
  benchmark smoke test).

### Changed

- SQLite `::compact` now returns an explicit "not supported" error instead
  of silently succeeding (SQLite reclaims deleted space itself; use
  `VACUUM` on the file manually if needed).
- `backup_db` on RocksDB now prefers the native checkpoint over the SQLite
  copy when RocksDB storage is in use.

### Fixed

- Parser panic (`unreachable!`) on `%return` with inline query clauses;
  they now parse and execute correctly.
- Lock poisoning no longer cascades into panics: lock acquisitions in the
  engine recover the guard instead (55 sites).

### Notes

- Vector quantization (int8/PQ) and a native RocksDB `MultiGet` bridge were
  evaluated for this release and deferred: both need dedicated design work
  (on-disk format / index dtype compatibility for quantization; CXX bridge
  surface for batch reads) rather than a safe increment here.

## 0.18.0

### Changed

- Aligned the engine with the unified Cozo-NG `0.18.0` release and the
  `cozo-ng-rocks 0.18.0` adapter, which now builds RocksDB 9.11.2.
- The public query API and storage formats are unchanged.

## 0.15.0

### Added

- `new_cozo_sqlite_with_options(path, SqliteOptions)` and `SqliteOptions`
  (`without_rowid`, `wal`, `synchronous_normal`, `cache_size_kib`). `new_cozo_sqlite`
  is unchanged and uses `SqliteOptions::default()`, which keeps the historical
  durability behaviour (rollback journal, `synchronous=FULL`).
- `DbInstance::new_sqlite_with_options`.
- Non-regression tests for the Sqlite backend (`tests/sqlite_regression.rs`).

### Changed

- Sqlite: newly created database files now use a `WITHOUT ROWID` table (single
  clustered B-tree). Existing files are not modified and stay fully compatible.
- Sqlite: cached statements are finalized before a connection returns to the pool,
  one mutex acquisition per point operation instead of two, and storage errors
  are returned as `Err` instead of panicking.
- No change to the public query API.

## 0.14.0

### Added

- `DbBuilder::block_cache_size(bytes)` sets the size of the shared LRU block
  cache. The existing `DbOpts::block_cache_size` field is now honored; `0`
  keeps the RocksDB default cache.

- `WriteBatch`, created with `RocksDb::new_write_batch()` and written with
  `RocksDb::write(&mut batch)`. It groups many puts into a single atomic RocksDB
  write (one WAL append instead of one per key), using the same write path and
  options as `RocksDb::raw_put`. `WriteBatch::put`, `len`, `is_empty`,
  `size_in_bytes` and `clear` are available.
- `SstWriter` and `WriteBatch` are now re-exported from the crate root.

### Fixed

- `open_db` no longer discards the block-based table options when
  `use_bloom_filter` is enabled. The bloom filter is now applied on top of the
  existing table options (`block_size`, index/filter block caching and
  pinning, `format_version`, or the settings loaded from an options file)
  instead of replacing them with a default `BlockBasedTableOptions`.
- The block cache size was previously hard-coded to 1 GiB and only applied
  when an options file was loaded. It now uses the configured size and is
  applied in every case.
- When loading an options file, the block cache is applied to the column
  family that is actually used, and an options file without any column family
  or without block-based table options is handled without undefined behavior.


## 0.13.2

- Patch release for publication and documentation.
- Added docs.rs metadata and a crate README. No engine API, behavior, or
  storage-format changes.

## 0.13.1

- Patch release aligned with the workspace bindings and RocksDB adapter.
- No engine API, behavior, or storage-format changes.

## 0.13.0

### Changed

- Optimized the stored-relation write path (`:put`, `:insert`, `:update`, `:rm`,
  `:delete`) in `query/stored/`:
  - Added a shared `WriteFlags` helper (`query/stored/flags.rs`) so the access
    check and the index/trigger/callback flags are computed in one place.
  - `:insert` no longer reads the existing row (the key is known to be absent).
  - `:delete` performs a single store read instead of `exists` followed by `get`.
  - `:update` only builds the previous row when indices, triggers or callbacks
    need it, and no longer clones untouched columns (for example large
    embeddings) otherwise.
  - Rows are now built with pre-sized buffers, and `:rm`/`:delete` keep their
    collected tuples as `Vec<Tuple>` instead of wrapping them in
    `DataValue::List`.
  - Trigger inputs for `:rm`/`:delete` are converted once instead of once per
    trigger.
- Moved the `Replace` error types in `query/stored.rs` to module level.
- Reading a corrupted value during `:update` now returns an error instead of
  panicking.
- No public API or storage-format changes.

### Fixed

- `:put` over an existing key now removes stale full-text (FTS) and LSH index
  entries even when the relation has no regular index.
- `:rm`/`:delete` on a temporary relation with `force_collect` now reads the
  previous values from the temporary store.

### Added

- New benchmark `benches/stored_write.rs` covering `:put`, `:update`, `:rm`,
  FTS and HNSW write paths. Run it with
  `cargo +nightly bench -p cozo-ng --features nightly-benchmarks --bench stored_write`.

## 0.12.2 

### Changed

- Split relational algebra and stored-relation query execution into focused
  modules without intentionally changing engine behavior or public interfaces.
- Fixed module visibility and imports introduced by the split.
- Replaced deprecated UUID and iterator APIs and removed an unused import.
- Updated the optional RocksDB adapter dependency to `cozo-ng-rocks 0.5.2`.

## 0.12.1

### Changed

- Split the query parser, HNSW runtime, and relation runtime into focused
  modules, preserving existing module paths and behavior.
- Updated the optional RocksDB adapter dependency to `cozo-ng-rocks 0.5.1`.
- No engine API or storage-format changes.

## 0.12.0

### Changed

- Updated the optional RocksDB adapter dependency to `cozo-ng-rocks 0.5.0`.

## 0.11.1

### Changed

- Updated the optional RocksDB adapter dependency to `cozo-ng-rocks 0.4.1`.
- No engine API or storage-format changes.

## 0.11.0

### Changed

- Released the engine as `cozo-ng 0.11.0`, keeping the Rust library name `cozo` and the `cozo::runtime::db` module path.
- Updated the documentation and the dependency example to `version = "0.11"`.
- No changes to the engine's public API or storage format are introduced by this release.

## 0.10.1

### Changed
- Aligned documentation and harmonized dependency versions across the project.

## 0.10.0

### Changed

- Moved the database runtime from the single `src/runtime/db.rs` file into focused modules under `src/runtime/db/`, preserving the existing `cozo::runtime::db` module path and public API.

## 0.9.0

### Fixed

- Made Rayon a required dependency because query evaluation and transaction execution use it regardless of default features.
- Enabled Rayon in the `graph-algo` feature so graph algorithms use their intended parallel implementations.

### Changed

- Updated the `rand` dependency to `0.10`.
- Migrated random-number generation to Rand 0.10's `rng`, `RngExt`, and `random_*` APIs.
- Updated the `thiserror` dependency to `2`.
- Continued the Rust-first focus on the embedded engine as a local data layer for AI agents and GraphRAG.

## 0.8.1

### Fixed

- Made Rayon a required engine dependency for builds with default features disabled.

## 0.8.0

### Changed

- Resumed independent maintenance from the CozoDB `0.7.6` codebase.
- Published the package as `cozo-ng` while preserving the Rust library name `cozo` for migration compatibility.
- Moved the maintained Rust workspace to edition 2024 and refreshed its dependencies.