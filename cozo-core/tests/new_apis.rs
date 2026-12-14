use std::collections::BTreeMap;

use cozo::{
    DataValue, DbInstance, QueryOutOptions, ScriptMutability, SortDir, Symbol,
};

fn mem_db() -> DbInstance {
    DbInstance::default()
}

fn create_t(db: &DbInstance) {
    db.run_default(":create t {id: Int => v: String}").unwrap();
    db.run_default("?[id, v] <- [[3, 'c'], [1, 'a'], [2, 'b']] :put t {id => v}")
        .unwrap();
}

#[test]
fn stats_sys_op_and_api() {
    let db = mem_db();
    create_t(&db);

    let stats = db.stats().unwrap();
    assert_eq!(stats.storage.kind, "mem");
    assert!(stats.storage.approximated_entries.unwrap_or(0) > 0);
    assert!(stats.fixed_rules > 0);

    let res = db
        .run_script("::stats", BTreeMap::new(), ScriptMutability::Immutable)
        .unwrap();
    assert_eq!(res.headers, vec!["metric", "value"]);
    let metrics: BTreeMap<String, DataValue> = res
        .rows
        .iter()
        .map(|row| (format!("{:?}", row[0]), row[1].clone()))
        .collect();
    assert!(format!("{:?}", metrics).contains("storage_kind"));
}

#[test]
fn run_script_with_options_limit_and_sort() {
    let db = mem_db();
    create_t(&db);

    let limited = db
        .run_script_with_options(
            "?[id] := *t{id}",
            BTreeMap::new(),
            ScriptMutability::Immutable,
            QueryOutOptions {
                limit: Some(2),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(limited.rows.len(), 2);

    let desc = db
        .run_script_with_options(
            "?[id] := *t{id}",
            BTreeMap::new(),
            ScriptMutability::Immutable,
            QueryOutOptions {
                sorters: vec![(Symbol::new("id", Default::default()), SortDir::Dsc)],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        desc.rows,
        vec![
            vec![DataValue::from(3)],
            vec![DataValue::from(2)],
            vec![DataValue::from(1)]
        ]
    );
}

#[test]
fn prepared_script_runs_repeatedly() {
    let db = mem_db();
    create_t(&db);

    let mut params = BTreeMap::new();
    params.insert("min".to_string(), DataValue::from(2));
    let prepared = db
        .prepare_script("?[id] := *t{id}, id > $min", params)
        .unwrap();
    assert_eq!(prepared.source(), "?[id] := *t{id}, id > $min");

    let first = db
        .run_prepared(&prepared, ScriptMutability::Immutable)
        .unwrap();
    assert_eq!(first.rows.len(), 1); // only id = 3 is > 2

    db.run_default("?[id, v] <- [[4, 'd']] :put t {id => v}")
        .unwrap();
    let second = db
        .run_prepared(&prepared, ScriptMutability::Immutable)
        .unwrap();
    assert_eq!(second.rows.len(), 2);
}

#[test]
fn run_script_iter_flattens_results() {
    let db = mem_db();
    let rows: Vec<_> = db
        .run_script_iter(
            "%return { ?[x] <- [[1], [2]] }, { ?[x] <- [[3]] }",
            BTreeMap::new(),
            ScriptMutability::Immutable,
        )
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        rows,
        vec![
            vec![DataValue::from(1)],
            vec![DataValue::from(2)],
            vec![DataValue::from(3)]
        ]
    );
}

#[test]
fn scan_relation_chunk_pages_match_export() {
    let db = mem_db();
    create_t(&db);

    let exported = db.export_relations(["t".to_string()].iter()).unwrap();
    let expected_rows = exported["t"].rows.clone();
    assert_eq!(expected_rows.len(), 3);

    let (headers, first) = db.scan_relation_chunk("t", 0, 2).unwrap();
    assert_eq!(headers, vec!["id", "v"]);
    let (_, second) = db.scan_relation_chunk("t", 2, 2).unwrap();
    let (_, empty) = db.scan_relation_chunk("t", 4, 2).unwrap();

    let mut paged = first;
    paged.extend(second);
    assert_eq!(paged, expected_rows);
    assert!(empty.is_empty());
}

#[test]
fn structured_error_has_code_and_message() {
    let db = mem_db();
    let err = db
        .run_script_structured(
            "?[x] <- [[1]] :put missing_relation {x}",
            BTreeMap::new(),
            ScriptMutability::Mutable,
        )
        .unwrap_err();
    assert!(!err.message.is_empty(), "info: {err:?}");
    assert!(!err.code.is_empty(), "info: {err:?}");
    assert!(err.display.contains("missing_relation") || err.message.contains("missing"));
}

#[cfg(feature = "storage-sqlite")]
#[test]
fn sqlite_compact_is_explicitly_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cozo.sqlite3");
    let db = DbInstance::new("sqlite", &path, "{}").unwrap();
    let err = db
        .run_script("::compact", BTreeMap::new(), ScriptMutability::Mutable)
        .unwrap_err();
    assert!(
        err.to_string().contains("not supported"),
        "unexpected error: {err}"
    );
}

#[cfg(feature = "storage-rocksdb")]
#[test]
fn rocksdb_checkpoint_backup_opens_as_database() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("db");
    let checkpoint_path = dir.path().join("checkpoint");

    let db = DbInstance::new("rocksdb", &db_path, "{}").unwrap();
    create_t(&db);
    db.backup_db(&checkpoint_path).unwrap();
    drop(db);

    // Restoring a checkpoint into a live database is rejected with guidance.
    let live = DbInstance::new("rocksdb", &db_path, "{}").unwrap();
    let err = live.restore_backup(&checkpoint_path).unwrap_err();
    assert!(
        err.to_string().contains("checkpoint"),
        "unexpected error: {err}"
    );
    drop(live);

    // The checkpoint directory opens directly as a database.
    let restored = DbInstance::new("rocksdb", &checkpoint_path, "{}").unwrap();
    let res = restored
        .run_script(
            "?[id, v] := *t{id, v}",
            BTreeMap::new(),
            ScriptMutability::Immutable,
        )
        .unwrap();
    assert_eq!(res.rows.len(), 3);
}
