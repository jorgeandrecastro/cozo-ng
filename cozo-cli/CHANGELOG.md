# Changelog

All notable changes to `cozo-ng-cli` are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## 0.18.0

### Changed

- Updated the engine dependency to Cozo-NG `0.18.0` and the cleaner dependency
  to `cozo-ng-cleaner 0.18.0`.
- No CLI command or output-format changes.

## 0.5.0

### Changed

- Updated the engine dependency to Cozo-NG `0.15.0` and the cleaner dependency
  to `cozo-ng-cleaner 0.1.6`.
- No CLI command or output-format changes.

## 0.4.0

### Changed

- Updated the engine dependency to Cozo-NG `0.14.0` and the cleaner dependency
  to `cozo-ng-cleaner 0.1.5`.
- No CLI command or output-format changes.

## 0.3.1

### Changed

- Added docs.rs metadata and updated dependencies for the Cozo-NG `0.13.2`
  release. The CLI depends on `cozo-ng-cleaner 0.1.4`.
- No CLI command or output-format changes.

## 0.3.0 

### Changed

- Updated the engine dependency to Cozo-NG `0.13.0`. The engine optimizes
  stored-relation writes and fixes stale FTS/LSH index cleanup,
  `:rm`/`:delete` with `force_collect` on temporary relations, and `:update`
  on corrupted values (now an error instead of a panic).
- Updated the optional cleaner dependency to `cozo-ng-cleaner 0.1.2`.
- No CLI command or output-format changes.

## 0.2.1

### Changed
- Updated the engine dependency to Cozo-NG `0.12.1`.
- No CLI API changes.

## 0.2.0

### Added
- `clean`: data cleaning and preparation with [`cozo-ng-cleaner`](https://github.com/jorgeandrecastro/cozo-ng/blob/main/cozo-cleaner/CHANGELOG.md) (normalization, typing,
  validation, deduplication, chunking, deterministic ids), writing a file or importing with `--into`; `--rejects`,
  `--dry-run`, `--example-config`. Behind the `cleaner` feature, enabled by default.

### Changed
- Updated the engine dependency to Cozo-NG `0.12.0`.
- Imports also coerce string values in typed columns to the destination relation's types.

## 0.1.0

### Added
- First crates.io release of the `cozo-ng` command-line tool.
- Query, REPL, schema, import/export, backup/restore, vector search,
  graph algorithms, remote server access, and shell completions.
