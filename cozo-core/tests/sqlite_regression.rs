// cozo-core/tests/sqlite_regression.rs
//
// Non-regression tests for the Sqlite storage backend.
// Uses only the public API: if this compiles and passes before AND after the
// optimisation, the observable behaviour is unchanged.
//
//   cargo test -p cozo-ng --features storage-sqlite --test sqlite_regression
//
// Sections 1 and 2 only use the pre-existing API: run them on the OLD sqlite.rs first.
// Section 3 needs `SqliteOptions` and `new_cozo_sqlite_with_options` to be re-exported
// from the crate root (see the note at the bottom of this file).


#![cfg(feature = "storage-sqlite")]

use cozo::{new_cozo_sqlite, DataValue, Db, NamedRows, ScriptMutability, SqliteStorage};
use std::collections::BTreeMap;
use tempfile::TempDir;

fn open() -> (TempDir, Db<SqliteStorage>) {
    let dir = TempDir::new().unwrap();
    let db = new_cozo_sqlite(dir.path().join("t.db")).unwrap();
    (dir, db)
}

fn run(db: &Db<SqliteStorage>, script: &str) -> NamedRows {
    db.run_script(script, Default::default(), ScriptMutability::Mutable)
        .unwrap()
}

fn fill(db: &Db<SqliteStorage>, rel: &str, n: i64) {
    let mut m = BTreeMap::new();
    m.insert(
        rel.to_string(),
        NamedRows {
            headers: vec!["k".into(), "v".into()],
            rows: (0..n)
                .map(|i| vec![DataValue::from(i), DataValue::from(i * 2)])
                .collect(),
            next: None,
        },
    );
    db.import_relations(m).unwrap();
}

// ---------------------------------------------------------------------------
// 1. Core behaviour
// ---------------------------------------------------------------------------

#[test]
fn put_get_update_rm() {
    let (_d, db) = open();
    run(&db, ":create plain {k: Int => v: Int}");
    run(&db, "?[k, v] <- [[1, 10]] :put plain {k => v}");
    run(&db, "?[k, v] <- [[1, 20]] :put plain {k => v}"); // upsert
    let r = run(&db, "?[v] := *plain{k: 1, v}");
    assert_eq!(r.rows, vec![vec![DataValue::from(20)]]);
    run(&db, "?[k] <- [[1]] :rm plain {k}");
    assert!(run(&db, "?[v] := *plain{k: 1, v}").rows.is_empty());
}

#[test]
fn range_scan_is_ordered_and_bounded() {
    let (_d, db) = open();
    run(&db, ":create plain {k: Int => v: Int}");
    fill(&db, "plain", 1000);
    let r = run(&db, "?[k] := *plain{k}, k >= 10, k < 20 :sort k");
    assert_eq!(r.rows.len(), 10);
    assert_eq!(r.rows[0][0], DataValue::from(10));
    assert_eq!(r.rows[9][0], DataValue::from(19));
    let c = run(&db, "?[count(k)] := *plain{k}");
    assert_eq!(c.rows[0][0], DataValue::from(1000));
}

#[test]
fn time_travel_skip_scan() {
    let (_d, db) = open();
    run(&db, ":create tt {k: Int, vld: Validity => v: Int}");
    run(
        &db,
        "?[k, vld, v] <- [[1, [0, true], 100], [1, [1, true], 200]] :put tt {k, vld => v}",
    );
    assert_eq!(
        run(&db, "?[v] := *tt{k: 1, v @ 0}").rows[0][0],
        DataValue::from(100)
    );
    assert_eq!(
        run(&db, "?[v] := *tt{k: 1, v @ 1}").rows[0][0],
        DataValue::from(200)
    );
}

#[test]
fn data_survives_reopen() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.db");
    {
        let db = new_cozo_sqlite(&path).unwrap();
        run(&db, ":create plain {k: Int => v: Int}");
        fill(&db, "plain", 500);
    } // db dropped: pooled connections released
    let db = new_cozo_sqlite(&path).unwrap();
    let c = run(&db, "?[count(k)] := *plain{k}");
    assert_eq!(c.rows[0][0], DataValue::from(500));
}

#[test]
fn failed_script_rolls_back() {
    let (_d, db) = open();
    run(&db, ":create plain {k: Int => v: Int}");
    // A multi-block script is a single transaction: the error must undo everything.
    let res = db.run_script(
        "{?[k, v] <- [[1, 1]] :put plain {k => v}} {?[x] := *does_not_exist{x}}",
        Default::default(),
        ScriptMutability::Mutable,
    );
    assert!(res.is_err());
    assert!(run(&db, "?[k] := *plain{k}").rows.is_empty());
}

#[test]
fn remove_relation_clears_range_then_recreate() {
    let (_d, db) = open();
    run(&db, ":create plain {k: Int => v: Int}");
    fill(&db, "plain", 2000);
    run(&db, "::remove plain"); // exercises del_range_from_persisted
    run(&db, ":create plain {k: Int => v: Int}");
    assert!(run(&db, "?[k] := *plain{k}").rows.is_empty());
}

#[test]
fn bulk_import_large() {
    let (_d, db) = open();
    run(&db, ":create plain {k: Int => v: Int}");
    fill(&db, "plain", 50_000); // exercises batch_put
    let c = run(&db, "?[count(k)] := *plain{k}");
    assert_eq!(c.rows[0][0], DataValue::from(50_000));
}

// ---------------------------------------------------------------------------
// 2. Connection pool, Drop ordering, concurrency
// ---------------------------------------------------------------------------

#[test]
fn many_transactions_reuse_pool() {
    // Stresses Drop + connection reuse (statements finalised before release).
    let (_d, db) = open();
    run(&db, ":create plain {k: Int => v: Int}");
    for i in 0..300 {
        run(&db, &format!("?[k, v] <- [[{i}, {i}]] :put plain {{k => v}}"));
        let r = run(&db, &format!("?[v] := *plain{{k: {i}, v}}"));
        assert_eq!(r.rows[0][0], DataValue::from(i));
    }
}

#[test]
fn scan_and_write_in_same_transaction() {
    // A range scan stays open while puts happen on the same connection.
    let (_d, db) = open();
    run(&db, ":create a {k: Int => v: Int}");
    run(&db, ":create b {k: Int => v: Int}");
    fill(&db, "a", 2000);
    run(&db, "?[k, v] := *a{k, v} :put b {k => v}");
    let c = run(&db, "?[count(k)] := *b{k}");
    assert_eq!(c.rows[0][0], DataValue::from(2000));
}

#[test]
fn concurrent_readers_and_writer() {
    let (_d, db) = open();
    run(&db, ":create plain {k: Int => v: Int}");
    fill(&db, "plain", 1000);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..50 {
                    let c = run(&db, "?[count(k)] := *plain{k}");
                    assert!(matches!(c.rows[0][0], DataValue::Num(_)));
                }
            });
        }
        s.spawn(|| {
            for i in 1000..1100 {
                run(&db, &format!("?[k, v] <- [[{i}, 0]] :put plain {{k => v}}"));
            }
        });
    });
    let c = run(&db, "?[count(k)] := *plain{k}");
    assert_eq!(c.rows[0][0], DataValue::from(1100));
}

// ---------------------------------------------------------------------------
// 3. New options API (requires the re-export, see note below)
// ---------------------------------------------------------------------------
mod options {
    use super::*;
    use cozo::{new_cozo_sqlite_with_options, SqliteOptions};

    #[test]
    fn default_options_equal_new_cozo_sqlite() {
        let dir = TempDir::new().unwrap();
        let db = new_cozo_sqlite_with_options(dir.path().join("t.db"), SqliteOptions::default())
            .unwrap();
        run(&db, ":create plain {k: Int => v: Int}");
        fill(&db, "plain", 100);
        let c = run(&db, "?[count(k)] := *plain{k}");
        assert_eq!(c.rows[0][0], DataValue::from(100));
    }

    #[test]
    fn wal_and_normal_sync_roundtrip() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("t.db");
        let opts = SqliteOptions {
            wal: true,
            synchronous_normal: true,
            cache_size_kib: Some(8192),
            ..Default::default()
        };
        {
            let db = new_cozo_sqlite_with_options(&path, opts.clone()).unwrap();
            run(&db, ":create plain {k: Int => v: Int}");
            fill(&db, "plain", 5000);
            std::thread::scope(|s| {
                for _ in 0..3 {
                    s.spawn(|| {
                        let c = run(&db, "?[count(k)] := *plain{k}");
                        assert!(matches!(c.rows[0][0], DataValue::Num(_)));
                    });
                }
            });
        }
        let db = new_cozo_sqlite_with_options(&path, opts).unwrap();
        let c = run(&db, "?[count(k)] := *plain{k}");
        assert_eq!(c.rows[0][0], DataValue::from(5000));
    }

    #[test]
    fn without_rowid_off_still_works() {
        let dir = TempDir::new().unwrap();
        let opts = SqliteOptions {
            without_rowid: false,
            ..Default::default()
        };
        let db = new_cozo_sqlite_with_options(dir.path().join("t.db"), opts).unwrap();
        run(&db, ":create plain {k: Int => v: Int}");
        fill(&db, "plain", 300);
        let r = run(&db, "?[k] := *plain{k}, k >= 5, k < 8 :sort k");
        assert_eq!(r.rows.len(), 3);
    }

    #[test]
    fn existing_file_reopened_with_other_options() {
        // A file created with the defaults must remain usable with WAL turned on.
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("t.db");
        {
            let db = new_cozo_sqlite(&path).unwrap();
            run(&db, ":create plain {k: Int => v: Int}");
            fill(&db, "plain", 200);
        }
        let opts = SqliteOptions {
            wal: true,
            ..Default::default()
        };
        let db = new_cozo_sqlite_with_options(&path, opts).unwrap();
        run(&db, "?[k, v] <- [[1000, 1]] :put plain {k => v}");
        let c = run(&db, "?[count(k)] := *plain{k}");
        assert_eq!(c.rows[0][0], DataValue::from(201));
    }
    #[test]
    fn backup_and_restore_roundtrip() {
    let dir = TempDir::new().unwrap();
    let bak = dir.path().join("bak.db");
    let dst_path = dir.path().join("dst.db");

    let src = new_cozo_sqlite(dir.path().join("src.db")).unwrap();
    run(&src, ":create plain {k: Int => v: Int}");
    fill(&src, "plain", 1000);
    src.backup_db(&bak).unwrap();

    {
        let dst = new_cozo_sqlite(&dst_path).unwrap();
        dst.restore_backup(&bak).unwrap();
    }
    // On rouvre : l'état en mémoire de la base restaurée est reconstruit depuis le fichier.
    let dst = new_cozo_sqlite(&dst_path).unwrap();
    let c = run(&dst, "?[count(k)] := *plain{k}");
    assert_eq!(c.rows[0][0], DataValue::from(1000));
}




}

// NOTE: in cozo-core/src/lib.rs, extend the existing sqlite re-export, e.g.
//   pub use storage::sqlite::{new_cozo_sqlite, new_cozo_sqlite_with_options,
//                             SqliteOptions, SqliteStorage};
// To run this file against the OLD sqlite.rs, comment out the `mod options` block.