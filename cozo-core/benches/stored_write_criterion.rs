/*
 * Copyright 2022, The Cozo Project Authors.
 *
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the Mozilla Public License, v. 2.0 wasn't distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
// cozo-core/benches/stored_write_criterion.rs
//
// Stable (criterion) version of the stored-relation write benchmarks.
// The original nightly `test`-based suite lives in `stored_write.rs`.
//
// Run with:
//   cargo bench -p cozo-ng --bench stored_write_criterion
// Smoke-test only (one quick iteration per bench):
//   cargo bench -p cozo-ng --bench stored_write_criterion -- --test

use std::collections::BTreeMap;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use cozo::{DataValue, DbInstance, ScriptMutability};

const ROWS: usize = 10_000;
const HNSW_ROWS: usize = 1_000;
const DIM: usize = 128;

fn new_db() -> DbInstance {
    DbInstance::new("mem", "", "").unwrap()
}

fn run(db: &DbInstance, script: &str, params: BTreeMap<String, DataValue>) {
    db.run_script(script, params, ScriptMutability::Mutable)
        .unwrap_or_else(|e| panic!("script failed: {script}\n{e:?}"));
}

fn params(rows: Vec<DataValue>) -> BTreeMap<String, DataValue> {
    let mut p = BTreeMap::new();
    p.insert("rows".to_string(), DataValue::List(rows));
    p
}

fn embedding(i: usize) -> DataValue {
    DataValue::List(
        (0..DIM)
            .map(|j| DataValue::from(((i * 31 + j) % 97) as f64 / 97.0))
            .collect(),
    )
}

fn plain_rows(n: usize, tag: &str) -> Vec<DataValue> {
    (0..n)
        .map(|i| {
            DataValue::List(vec![
                DataValue::from(i as i64),
                DataValue::from(format!("{tag}-{i}")),
                DataValue::from(i as f64 * 0.5),
            ])
        })
        .collect()
}

fn emb_rows(n: usize, tag: &str) -> Vec<DataValue> {
    (0..n)
        .map(|i| {
            DataValue::List(vec![
                DataValue::from(i as i64),
                DataValue::from(format!("{tag}-{i}")),
                embedding(i),
            ])
        })
        .collect()
}

fn doc_rows(n: usize, tag: &str) -> Vec<DataValue> {
    (0..n)
        .map(|i| {
            DataValue::List(vec![
                DataValue::from(i as i64),
                DataValue::from(format!("{tag} document number {i} about graphs and vectors")),
            ])
        })
        .collect()
}

fn bench_write(c: &mut Criterion) {
    let mut group = c.benchmark_group("stored_write");
    group.measurement_time(Duration::from_secs(5));

    group.bench_function("put_plain", |b| {
        let db = new_db();
        run(&db, ":create plain {id: Int => name: String, score: Float}", Default::default());
        let rows = plain_rows(ROWS, "a");
        b.iter(|| {
            run(
                &db,
                "?[id, name, score] <- $rows :put plain {id => name, score}",
                params(rows.clone()),
            );
        });
    });

    group.bench_function("put_with_index", |b| {
        let db = new_db();
        run(&db, ":create idx_rel {id: Int => name: String, score: Float}", Default::default());
        run(&db, "::index create idx_rel:by_name {name}", Default::default());
        let rows = plain_rows(ROWS, "a");
        b.iter(|| {
            run(
                &db,
                "?[id, name, score] <- $rows :put idx_rel {id => name, score}",
                params(rows.clone()),
            );
        });
    });

    group.bench_function("put_overwrite_changing_value_with_index", |b| {
        let db = new_db();
        run(&db, ":create idx_rel {id: Int => name: String, score: Float}", Default::default());
        run(&db, "::index create idx_rel:by_name {name}", Default::default());
        let rows_a = plain_rows(ROWS, "a");
        let rows_b = plain_rows(ROWS, "b");
        run(
            &db,
            "?[id, name, score] <- $rows :put idx_rel {id => name, score}",
            params(rows_a.clone()),
        );
        let mut flip = false;
        b.iter(|| {
            flip = !flip;
            let rows = if flip { rows_b.clone() } else { rows_a.clone() };
            run(
                &db,
                "?[id, name, score] <- $rows :put idx_rel {id => name, score}",
                params(rows),
            );
        });
    });

    group.bench_function("update_column_without_index", |b| {
        let db = new_db();
        run(
            &db,
            &format!(":create emb {{id: Int => name: String, v: <F32; {DIM}>}}"),
            Default::default(),
        );
        run(
            &db,
            "?[id, name, v] <- $rows :put emb {id => name, v}",
            params(emb_rows(ROWS, "init")),
        );
        let upd: Vec<DataValue> = (0..ROWS)
            .map(|i| DataValue::List(vec![DataValue::from(i as i64), DataValue::from(format!("u-{i}"))]))
            .collect();
        b.iter(|| {
            run(
                &db,
                "?[id, name] <- $rows :update emb {id, name}",
                params(upd.clone()),
            );
        });
    });

    group.bench_function("remove_then_reinsert_plain", |b| {
        let db = new_db();
        run(&db, ":create rm_rel {id: Int => name: String, score: Float}", Default::default());
        let rows = plain_rows(ROWS, "a");
        let keys: Vec<DataValue> = (0..ROWS)
            .map(|i| DataValue::List(vec![DataValue::from(i as i64)]))
            .collect();
        run(
            &db,
            "?[id, name, score] <- $rows :put rm_rel {id => name, score}",
            params(rows.clone()),
        );
        b.iter(|| {
            run(&db, "?[id] <- $rows :rm rm_rel {id}", params(keys.clone()));
            run(
                &db,
                "?[id, name, score] <- $rows :put rm_rel {id => name, score}",
                params(rows.clone()),
            );
        });
    });

    group.finish();
}

fn bench_fts_hnsw(c: &mut Criterion) {
    let mut group = c.benchmark_group("stored_write_fts_hnsw");
    group.measurement_time(Duration::from_secs(5));

    group.bench_function("put_overwrite_fts_only", |b| {
        let db = new_db();
        run(&db, ":create docs {id: Int => body: String}", Default::default());
        run(
            &db,
            "::fts create docs:fts {extractor: body, tokenizer: Simple, filters: [Lowercase]}",
            Default::default(),
        );
        let rows_a = doc_rows(HNSW_ROWS, "alpha");
        let rows_b = doc_rows(HNSW_ROWS, "beta");
        run(&db, "?[id, body] <- $rows :put docs {id => body}", params(rows_a.clone()));
        let mut flip = false;
        b.iter(|| {
            flip = !flip;
            let rows = if flip { rows_b.clone() } else { rows_a.clone() };
            run(&db, "?[id, body] <- $rows :put docs {id => body}", params(rows));
        });
    });

    group.bench_function("put_hnsw", |b| {
        let db = new_db();
        run(
            &db,
            &format!(":create items {{id: Int => name: String, v: <F32; {DIM}>}}"),
            Default::default(),
        );
        run(
            &db,
            &format!(
                "::hnsw create items:vec {{dim: {DIM}, m: 16, dtype: F32, fields: [v], \
                 distance: Cosine, ef_construction: 50}}"
            ),
            Default::default(),
        );
        let rows = emb_rows(HNSW_ROWS, "a");
        b.iter(|| {
            run(
                &db,
                "?[id, name, v] <- $rows :put items {id => name, v}",
                params(rows.clone()),
            );
        });
    });

    group.finish();
}

criterion_group!(benches, bench_write, bench_fts_hnsw);
criterion_main!(benches);
