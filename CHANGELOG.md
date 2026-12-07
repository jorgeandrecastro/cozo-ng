# Changelog

## 0.18.0

### Changed

- Unified every publishable workspace crate at `0.18.0`: engine `cozo-ng`,
  RocksDB adapter `cozo-ng-rocks`, cleaner `cozo-ng-cleaner`, CLI
  `cozo-ng-cli`, standalone server `cozo-ng-bin`, Python binding
  `cozo-ng-python`, and the C/Java/Node.js/Swift/WASM bindings.
- Updated `cozo-ng-rocks` to RocksDB 9.11.2 with a refreshed source list,
  Linux/aarch64 build flags, and transaction bridge fixes for range
  tombstones, column-family reads, option lifetime, and database keepalive.
- The engine's public query API and existing database files remain compatible.

## 0.15.0

### Changed

- Released the engine as `cozo-ng 0.15.0`, with configurable SQLite options
  and reduced SQLite storage overhead. Existing database files remain
  compatible, and the public query API is unchanged.
- Aligned the workspace release: RocksDB adapter `cozo-ng-rocks 0.8.0`,
  cleaner `cozo-ng-cleaner 0.1.6`, CLI `cozo-ng-cli 0.5.0`, standalone server
  `cozo-ng-bin 0.17.0`, Python binding `cozo-ng-python 0.16.0`, and C/Java/
  Node.js/Swift/WASM bindings `0.15.0`.

## 0.14.0

### Added

- Added configurable RocksDB block cache sizing and grouped atomic write batches.
- Added `WriteBatch` and `SstWriter` re-exports and the
  `DbBuilder::block_cache_size` API to `cozo-ng-rocks`.

### Fixed

- Fixed bloom-filter table options replacing block cache and options-file
  table settings.
- Fixed block cache sizing and column-family selection when options files are
  used.

### Changed

- Aligned the workspace release: engine `cozo-ng 0.14.0`, RocksDB adapter
  `cozo-ng-rocks 0.7.0`, cleaner `cozo-ng-cleaner 0.1.5`, CLI
  `cozo-ng-cli 0.4.0`, standalone server `cozo-ng-bin 0.16.0`, Python binding
  `cozo-ng-python 0.15.0`, and C/Java/Node.js/Swift/WASM bindings `0.14.0`.

## 0.13.2

### Changed

- Aligned the workspace release for crates.io: engine `cozo-ng 0.13.2`,
  RocksDB adapter `cozo-ng-rocks 0.6.2`, cleaner `cozo-ng-cleaner 0.1.4`,
  CLI `cozo-ng-cli 0.3.1`, standalone server `cozo-ng-bin 0.15.2`, Python
  binding `cozo-ng-python 0.14.2`, and C/Java/Node.js/Swift/WASM bindings
  `0.13.2`.
- Added docs.rs metadata and rustdoc landing pages to the publishable crates.
- Added a docs.rs-safe build path for `cozo-ng-rocks` that avoids compiling
  vendored native RocksDB sources during documentation builds.

Notable changes to Cozo-NG are documented here. Cozo-NG is an independent
community continuation of CozoDB; upstream release history is not Cozo-NG
release history.

## 0.13.1

### Changed

- Aligned the engine and workspace crates for the Cozo-NG `0.13.1` patch
  release. No public engine API or storage-format changes.
- Updated the RocksDB adapter to `cozo-ng-rocks 0.6.1`, the Python binding to
  `cozo-ng-python 0.14.1`, the standalone server to `cozo-ng-bin 0.15.1`, and
  the C, Java, Node.js, Swift, and WebAssembly bindings to `0.13.1`.

## 0.13.0

### Changed

- Optimized stored-relation writes (`:put`, `:insert`, `:update`, `:rm`, and
  `:delete`), reducing unnecessary reads, row copies, and trigger conversions.
- Updated the workspace to engine `cozo-ng 0.13.0`, CLI `cozo-ng-cli 0.3.0`,
  server `cozo-ng-bin 0.15.0`, RocksDB adapter `cozo-ng-rocks 0.6.0`, Python
  binding `cozo-ng-python 0.14.0`, and C, Java, Node.js, Swift, and WebAssembly
  binding crates `0.13.0`.
- No public engine API or storage-format changes.

### Fixed

- Removed stale full-text and LSH index entries when `:put` replaces an
  existing row, even without a regular index.
- Corrected `:rm`/`:delete` with `force_collect` on temporary relations to
  read previous values from the temporary store.
- Return an error instead of panicking when `:update` reads a corrupted value.

### Added

- Added the `stored_write` benchmark for stored-relation and index writes; see
  the [engine changelog](cozo-core/CHANGELOG.md) for details.

## 0.12.2

### Changed

- Split relational algebra and stored-relation query code into focused modules,
  preserving existing interfaces and behavior.
- Fixed module visibility and imports after the relational algebra split, and
  replaced deprecated UUID and iterator APIs.
- Prepared patch release notes for the workspace crates.

## 0.12.1

### Changed

- Released the `cozo-ng` engine crate as `0.12.1`.
- Split the query parser, HNSW runtime, and relation runtime into focused modules without changing their existing module paths or engine behavior.
- Aligned the Rust bindings to `0.12.1`, the standalone server to `0.13.1`, and the CLI to `0.2.1` with the engine release.
- Updated the RocksDB adapter to `cozo-ng-rocks 0.5.1` for the `0.12.1` engine.
- No engine API or storage-format changes.

## 0.12.0

### Added

- Added the independent `cozo-ng-cleaner 0.1.0` crate for data cleaning and preparation pipelines.
- Added the `clean` command to `cozo-ng-cli 0.2.0`, with file output and import into existing relations; the `cleaner` feature is enabled by default.

### Changed

- Updated the engine and binding crates to `0.12.0`, the RocksDB adapter to `0.5.0`, and the standalone server to `0.13.0`.

## 0.11.1

### Added

- Added `cozo-ng-cli 0.1.0`, a standalone CLI for embedded and remote databases, with query, REPL, import/export, schema, vector, and graph commands.
- Documented CLI installation and common workflows in the main README.

### Changed

- Updated the engine and binding crates to `0.11.1`, the RocksDB adapter to `0.4.1`, and the standalone server to `0.12.1` for the crates.io release.

## 0.11.0

### Added

- Added a `Dockerfile` and `.dockerignore` to build a container image of the standalone server (`cozo-bin`) with the RocksDB storage engine, listening on port `9070` and storing data in a `/data` volume.
- Added a `Docker.yaml` GitHub Actions workflow that builds the image on pull requests and publishes it to `ghcr.io/jorgeandrecastro/cozo-bin` on pushes to `main` and on `v*` tags, with branch, version, and commit SHA tags.
- Documented the Docker image in the README: what it is for, quick start, how to read the authentication token generated by the server, Docker Compose, building locally, and security notes.

### Changed

- Updated the Rust engine and binding crates to `0.11.0`, targeting the Cozo-NG 0.11 engine. Existing public APIs and storage behavior are unchanged.
- Updated the RocksDB adapter to `cozo-ng-rocks 0.3.2` for the Cozo-NG 0.11 engine.
- Released the standalone server separately as `cozo-ng-bin 0.12.0`; see its changelog for the Axum route fix and Docker image.

### Fixed

- Updated the standalone server routes to the axum 0.8 path syntax (`/{param}` instead of `/:param`); the server previously panicked at startup. This fix ships in `cozo-ng-bin 0.12.0`.
- Fixed the `build.yml` workflow to build and test the renamed `cozo-ng` package.

### Notes

- The Docker image additions are distribution tooling and documentation; they do not change the engine API or storage behavior. The server and adapter releases are tracked in their crate changelogs.


## 0.10.1

- Aligned documentation and harmonized dependency versions across the project.


## 0.10.0

### Changed

- Released the Rust engine as `cozo-ng 0.10.0`, preserving the Rust library name `cozo`.
- Moved the database runtime from the single `cozo-core/src/runtime/db.rs` file into focused modules under `cozo-core/src/runtime/db/`, preserving the existing `cozo::runtime::db` module path and public API.

## 0.9.0

### Changed

- Clarified Cozo-NG's independent project direction: Rust-first maintenance of the embedded database engine, positioned as a local data layer for AI agents and GraphRAG.
- Kept non-Rust bindings open to community contributions without making them part of the core maintenance commitment.
- Updated the Rust server and binding crates to version `0.9.0` and the RocksDB adapter to `0.3.0`; these crate versions do not imply releases of the upstream npm, PyPI, CocoaPods, or other packages.

### Fixed

- Made Rayon a required engine dependency because query evaluation and transaction execution use it even when default features are disabled.
- Enabled Rayon when the `graph-algo` feature is selected so graph algorithms use the intended parallel implementations.
- Updated the engine's `rand` and `thiserror` dependencies.
- Migrated the engine's random-number generation calls to Rand 0.10.

## 0.8.1

### Fixed

- Made Rayon a required engine dependency because query evaluation and transaction execution use it even when default features are disabled.
- Updated workspace bindings to depend on `cozo-ng 0.8.1`, so their published packages resolve the fixed engine release.

## 0.8.0

### Added

- Resumed independent community maintenance of the CozoDB Rust core.
- Added this changelog and documented the project's maintenance, contribution, compatibility, and release policies.
- Preserved the Rust library name `cozo` so existing Rust imports can remain unchanged when migrating to the `cozo-ng` package.

### Changed

- Renamed the published core package to `cozo-ng`; the library target remains `cozo`.
- Prefixed the RocksDB and binding/server Cargo packages with `cozo-ng-` to avoid publishing under upstream crate names, while preserving native library names where practical.
- Moved the maintained Rust workspace to edition 2024.
- Refreshed the lockfile to current versions compatible with the declared dependency ranges, including updates across Serde, Tokio, Pest, UUID, Rayon, SQLite, and WASM tooling.
- Renamed the RocksDB binding package to `cozo-ng-rocks 0.2.0` and retained its Rust library name `cozorocks`.

### Compatibility

- To migrate from the original `cozo` crate while keeping `use cozo::*`, declare `cozo = { package = "cozo-ng", version = "0.8" }`.
- This is a pre-1.0 release. API and storage-format compatibility is not guaranteed across minor releases; consult this changelog before upgrading.