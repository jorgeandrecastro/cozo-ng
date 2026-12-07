# Changelog

## 0.18.0

- Updated the engine dependency to Cozo-NG `0.18.0`.
- No example behavior changes. This crate remains internal and is not published.

## 0.2.4

- Updated the engine dependency to Cozo-NG `0.15.0`.
- No example behavior changes.

## 0.2.3

- Updated the engine dependency to Cozo-NG `0.14.0`.
- No example API changes.

## 0.2.1 

### Changed

- Updated the engine dependency to Cozo-NG `0.13.0`. The engine optimizes
  stored-relation writes and fixes stale FTS/LSH index cleanup,
  `:rm`/`:delete` with `force_collect` on temporary relations, and `:update`
  on corrupted values (now an error instead of a panic). No example behavior
  changes.
