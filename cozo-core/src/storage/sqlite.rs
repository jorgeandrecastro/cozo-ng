/*
 * Copyright 2022, The Cozo Project Authors.
 *
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file,
 * You can obtain one at https://mozilla.org/MPL/2.0/.
 */
// cozo-core/src/storage/sqlite.rs

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ::sqlite::Connection;
use crossbeam::sync::{ShardedLock, ShardedLockReadGuard, ShardedLockWriteGuard};
use either::{Either, Left, Right};
use miette::{bail, miette, IntoDiagnostic, Result};
use sqlite::{ConnectionThreadSafe, State, Statement};

use crate::data::tuple::{check_key_for_validity, Tuple};
use crate::data::value::ValidityTs;
use crate::runtime::relation::{decode_tuple_from_kv, extend_tuple_from_v};
use crate::storage::{Storage, StorageStats, StoreTx};
use crate::utils::swap_option_result;

/// Tuning options for the Sqlite storage engine.
///
/// [`SqliteOptions::default()`] keeps the historical durability behaviour
/// (rollback journal, `synchronous=FULL`): only `without_rowid` is enabled,
/// and it affects newly created database files only.
#[derive(Clone, Debug)]
pub struct SqliteOptions {
    /// Store the key/value table as a single clustered B-tree (`WITHOUT ROWID`).
    /// Only applies when the database file is created; existing files are untouched.
    pub without_rowid: bool,
    /// Use `journal_mode=WAL`. The mode is persisted in the database file.
    /// Note that a valid backup then includes the `-wal` and `-shm` files.
    pub wal: bool,
    /// Use `synchronous=NORMAL`. Combined with WAL this survives an application
    /// crash, but the latest commits can be lost on power failure.
    pub synchronous_normal: bool,
    /// Page cache size, in KiB, **per connection** (the pool holds several).
    pub cache_size_kib: Option<u32>,
}

impl Default for SqliteOptions {
    fn default() -> Self {
        Self {
            without_rowid: true,
            wal: false,
            synchronous_normal: false,
            cache_size_kib: None,
        }
    }
}

impl SqliteOptions {
    fn pragmas(&self) -> String {
        let mut s = String::new();
        if self.wal {
            s.push_str("pragma journal_mode = wal;");
        }
        if self.synchronous_normal {
            s.push_str("pragma synchronous = normal;");
        }
        if let Some(kib) = self.cache_size_kib {
            s.push_str(&format!("pragma cache_size = -{};", kib));
        }
        s
    }
}

fn open_conn(path: &Path, opts: &SqliteOptions) -> Result<ConnectionThreadSafe> {
    let conn = Connection::open_thread_safe(path).into_diagnostic()?;
    let pragmas = opts.pragmas();
    if !pragmas.is_empty() {
        conn.execute(pragmas).into_diagnostic()?;
    }
    Ok(conn)
}

/// The Sqlite storage engine
#[derive(Clone)]
pub struct SqliteStorage {
    lock: Arc<ShardedLock<()>>,
    name: PathBuf,
    pool: Arc<Mutex<Vec<ConnectionThreadSafe>>>,
    options: SqliteOptions,
}

/// Create a sqlite backed database.
/// Supports concurrent readers but only a single writer.
///
/// You must provide a disk-based path: `:memory:` is not OK.
/// If you want a pure memory storage, use [`new_cozo_mem`](crate::new_cozo_mem).
pub fn new_cozo_sqlite(path: impl AsRef<Path>) -> Result<crate::Db<SqliteStorage>> {
    new_cozo_sqlite_with_options(path, SqliteOptions::default())
}

/// Same as [`new_cozo_sqlite`], with explicit tuning options.
pub fn new_cozo_sqlite_with_options(
    path: impl AsRef<Path>,
    options: SqliteOptions,
) -> Result<crate::Db<SqliteStorage>> {
    if path.as_ref().to_str() == Some("") {
        bail!("empty path for sqlite storage")
    }
    let conn = open_conn(path.as_ref(), &options)?;
    let query = if options.without_rowid {
        r#"
        create table if not exists cozo
        (
            k BLOB primary key,
            v BLOB
        ) without rowid;
    "#
    } else {
        r#"
        create table if not exists cozo
        (
            k BLOB primary key,
            v BLOB
        );
    "#
    };
    conn.execute(query).into_diagnostic()?;
    // Return this first connection to the pool instead of discarding it.
    let pool = Arc::new(Mutex::new(vec![conn]));

    let ret = crate::Db::new(SqliteStorage {
        lock: Default::default(),
        name: PathBuf::from(path.as_ref()),
        pool,
        options,
    })?;

    ret.initialize()?;
    Ok(ret)
}

impl<'s> Storage<'s> for SqliteStorage {
    type Tx = SqliteTx<'s>;

    fn transact(&'s self, write: bool) -> Result<Self::Tx> {
        // Take the lock first, so that we do not hold a pooled connection while waiting.
        let lock = if write {
            Right(self.lock.write().unwrap_or_else(|e| e.into_inner()))
        } else {
            Left(self.lock.read().unwrap_or_else(|e| e.into_inner()))
        };
        let pooled = self
            .pool
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop();
        let conn = match pooled {
            Some(conn) => conn,
            None => open_conn(&self.name, &self.options)?,
        };
        if write {
            // On failure `conn` is simply dropped (closed) and `lock` released.
            conn.execute("begin;").into_diagnostic()?;
        }
        Ok(SqliteTx {
            lock,
            storage: self,
            conn: Some(conn),
            stmts: [
                Mutex::new(None),
                Mutex::new(None),
                Mutex::new(None),
                Mutex::new(None),
            ],
            committed: false,
        })
    }

    fn batch_put<'a>(
        &'a self,
        data: Box<dyn Iterator<Item = Result<(Vec<u8>, Vec<u8>)>> + 'a>,
    ) -> Result<()> {
        let mut tx = self.transact(true)?;
        for result in data {
            let (key, val) = result?;
            tx.put(&key, &val)?;
        }
        tx.commit()?;
        Ok(())
    }

    fn range_compact(&'_ self, _lower: &[u8], _upper: &[u8]) -> Result<()> {
        // Deleted entries are reclaimed by SQLite itself (freelist); there is
        // no per-range compaction to run. Report this honestly instead of
        // silently succeeding: `VACUUM` remains available manually on the
        // database file.
        bail!("compaction is not supported by the sqlite storage engine")
    }

    fn stats(&self) -> Result<StorageStats> {
        let tx = self.transact(false)?;
        let count = tx.range_count(&[], &[0xFF])?;
        Ok(StorageStats {
            kind: "sqlite",
            approximated_entries: Some(count as u64),
        })
    }

    fn storage_kind(&self) -> &'static str {
        "sqlite"
    }
}

pub struct SqliteTx<'a> {
    lock: Either<ShardedLockReadGuard<'a, ()>, ShardedLockWriteGuard<'a, ()>>,
    storage: &'a SqliteStorage,
    conn: Option<ConnectionThreadSafe>,
    stmts: [Mutex<Option<Statement<'a>>>; N_CACHED_QUERIES],
    committed: bool,
}

unsafe impl Sync for SqliteTx<'_> {}

const N_QUERIES: usize = 7;
const N_CACHED_QUERIES: usize = 4;
const QUERIES: [&str; N_QUERIES] = [
    "select v from cozo where k = ?;",
    "insert into cozo(k, v) values (?, ?) on conflict(k) do update set v=excluded.v;",
    "delete from cozo where k = ?;",
    "select 1 from cozo where k = ?;",
    "select k, v from cozo where k >= ? and k < ? order by k;",
    "select k, v from cozo where k >= ? and k < ? order by k limit 1;",
    "select count(*) from cozo where k >= ? and k < ?;",
];

const GET_QUERY: usize = 0;
const PUT_QUERY: usize = 1;
const DEL_QUERY: usize = 2;
const EXISTS_QUERY: usize = 3;
const RANGE_QUERY: usize = 4;
const SKIP_RANGE_QUERY: usize = 5;
const COUNT_RANGE_QUERY: usize = 6;

impl Drop for SqliteTx<'_> {
    fn drop(&mut self) {
        // 1. Finalize every cached statement BEFORE the connection goes back to the
        //    pool: otherwise another thread could pick up a connection that still has
        //    live statements (and possibly an open read cursor) attached to it.
        for stmt in &self.stmts {
            let mut guard = stmt.lock().unwrap_or_else(|e| e.into_inner());
            *guard = None;
        }
        // 2. Roll back an unfinished write transaction.
        if self.lock.is_right() && !self.committed {
            if let Some(conn) = self.conn.as_ref() {
                let _ = conn.execute("rollback;");
            }
        }
        // 3. Only now give the connection back.
        if let Some(conn) = self.conn.take() {
            let mut pool = self
                .storage
                .pool
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            pool.push(conn);
        }
    }
}

impl<'s> SqliteTx<'s> {
    /// Runs `f` on the cached statement `idx` (prepared lazily), after resetting it.
    /// A single mutex acquisition per operation.
    fn with_stmt<R>(
        &self,
        idx: usize,
        f: impl FnOnce(&mut Statement<'s>) -> Result<R>,
    ) -> Result<R> {
        let mut guard = self.stmts[idx].lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let prepared = self
                .conn
                .as_ref()
                .unwrap()
                .prepare(QUERIES[idx])
                .into_diagnostic()?;

            // Casting away the lifetime!
            // This is OK because we are abiding by the contract of the underlying C pointer,
            // as required by Sqlite's implementation. Statements are finalized in `Drop`
            // before the connection is released.
            let prepared: Statement<'s> = unsafe { std::mem::transmute(prepared) };

            *guard = Some(prepared)
        }
        let stmt = guard.as_mut().unwrap();
        stmt.reset().into_diagnostic()?;
        let res = f(stmt);
        // Release any read cursor / lock held by the statement as early as possible.
        let _ = stmt.reset();
        res
    }

    /// Prepares an uncached statement of the `k >= ? and k < ?` family and binds the bounds.
    fn prepare_range<'a>(
        &'a self,
        idx: usize,
        lower: &[u8],
        upper: &[u8],
    ) -> Result<Statement<'a>> {
        let mut statement = self
            .conn
            .as_ref()
            .unwrap()
            .prepare(QUERIES[idx])
            .into_diagnostic()?;
        statement.bind((1, lower)).into_diagnostic()?;
        statement.bind((2, upper)).into_diagnostic()?;
        Ok(statement)
    }
}

impl<'s> StoreTx<'s> for SqliteTx<'s> {
    fn get(&self, key: &[u8], _for_update: bool) -> Result<Option<Vec<u8>>> {
        self.with_stmt(GET_QUERY, |statement| {
            statement.bind((1, key)).into_diagnostic()?;
            Ok(match statement.next().into_diagnostic()? {
                State::Row => Some(statement.read::<Vec<u8>, _>(0).into_diagnostic()?),
                State::Done => None,
            })
        })
    }

    fn put(&mut self, key: &[u8], val: &[u8]) -> Result<()> {
        self.par_put(key, val)
    }

    fn supports_par_put(&self) -> bool {
        true
    }

    fn par_put(&self, key: &[u8], val: &[u8]) -> Result<()> {
        self.with_stmt(PUT_QUERY, |statement| {
            statement.bind((1, key)).into_diagnostic()?;
            statement.bind((2, val)).into_diagnostic()?;
            while statement.next().into_diagnostic()? != State::Done {}
            Ok(())
        })
    }

    fn del(&mut self, key: &[u8]) -> Result<()> {
        self.par_del(key)
    }

    fn par_del(&self, key: &[u8]) -> Result<()> {
        self.with_stmt(DEL_QUERY, |statement| {
            statement.bind((1, key)).into_diagnostic()?;
            while statement.next().into_diagnostic()? != State::Done {}
            Ok(())
        })
    }

    fn del_range_from_persisted(&mut self, lower: &[u8], upper: &[u8]) -> Result<()> {
        let query = "delete from cozo where k >= ? and k < ?;";
        let mut statement = self
            .conn
            .as_ref()
            .unwrap()
            .prepare(query)
            .into_diagnostic()?;
        statement.bind((1, lower)).into_diagnostic()?;
        statement.bind((2, upper)).into_diagnostic()?;
        while statement.next().into_diagnostic()? != State::Done {}
        Ok(())
    }

    fn exists(&self, key: &[u8], _for_update: bool) -> Result<bool> {
        self.with_stmt(EXISTS_QUERY, |statement| {
            statement.bind((1, key)).into_diagnostic()?;
            Ok(match statement.next().into_diagnostic()? {
                State::Row => true,
                State::Done => false,
            })
        })
    }

    fn commit(&mut self) -> Result<()> {
        if self.lock.is_right() {
            if !self.committed {
                self.conn
                    .as_ref()
                    .unwrap()
                    .execute("commit;")
                    .into_diagnostic()?;
                self.committed = true;
            } else {
                bail!("multiple commits")
            }
        }
        Ok(())
    }

    fn range_scan_tuple<'a>(
        &'a self,
        lower: &[u8],
        upper: &[u8],
    ) -> Box<dyn Iterator<Item = Result<Tuple>> + 'a>
    where
        's: 'a,
    {
        // Range scans cannot use cached prepared statements, as several of them
        // can be used at the same time.
        match self.prepare_range(RANGE_QUERY, lower, upper) {
            Ok(statement) => Box::new(TupleIter(statement)),
            Err(err) => Box::new(std::iter::once(Err(err))),
        }
    }

    fn range_skip_scan_tuple<'a>(
        &'a self,
        lower: &[u8],
        upper: &[u8],
        valid_at: ValidityTs,
    ) -> Box<dyn Iterator<Item = Result<Tuple>> + 'a> {
        match self.conn.as_ref().unwrap().prepare(QUERIES[SKIP_RANGE_QUERY]) {
            Ok(statement) => Box::new(SkipIter {
                stmt: statement,
                valid_at,
                next_bound: lower.to_vec(),
                upper_bound: upper.to_vec(),
            }),
            Err(err) => Box::new(std::iter::once(Err(miette!(err)))),
        }
    }

    fn range_scan<'a>(
        &'a self,
        lower: &[u8],
        upper: &[u8],
    ) -> Box<dyn Iterator<Item = Result<(Vec<u8>, Vec<u8>)>> + 'a>
    where
        's: 'a,
    {
        match self.prepare_range(RANGE_QUERY, lower, upper) {
            Ok(statement) => Box::new(RawIter(statement)),
            Err(err) => Box::new(std::iter::once(Err(err))),
        }
    }

    fn range_count<'a>(&'a self, lower: &[u8], upper: &[u8]) -> Result<usize>
    where
        's: 'a,
    {
        let mut statement = self.prepare_range(COUNT_RANGE_QUERY, lower, upper)?;
        match statement.next().into_diagnostic()? {
            State::Done => bail!("range count query returned no rows"),
            State::Row => {
                let k = statement.read::<i64, _>(0).into_diagnostic()?;
                Ok(k as usize)
            }
        }
    }

    fn total_scan<'a>(&'a self) -> Box<dyn Iterator<Item = Result<(Vec<u8>, Vec<u8>)>> + 'a>
    where
        's: 'a,
    {
        match self
            .conn
            .as_ref()
            .unwrap()
            .prepare("select k, v from cozo order by k;")
        {
            Ok(statement) => Box::new(RawIter(statement)),
            Err(err) => Box::new(std::iter::once(Err(miette!(err)))),
        }
    }
}

fn read_kv(stmt: &Statement<'_>) -> Result<(Vec<u8>, Vec<u8>)> {
    let k = stmt.read::<Vec<u8>, _>(0).into_diagnostic()?;
    let v = stmt.read::<Vec<u8>, _>(1).into_diagnostic()?;
    Ok((k, v))
}

struct TupleIter<'l>(Statement<'l>);

impl<'l> Iterator for TupleIter<'l> {
    type Item = Result<Tuple>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.0.next() {
            Ok(State::Done) => None,
            Ok(State::Row) => Some(
                read_kv(&self.0).map(|(k, v)| decode_tuple_from_kv(&k, &v, None)),
            ),
            Err(err) => Some(Err(miette!(err))),
        }
    }
}

struct RawIter<'l>(Statement<'l>);

impl<'l> Iterator for RawIter<'l> {
    type Item = Result<(Vec<u8>, Vec<u8>)>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.0.next() {
            Ok(State::Done) => None,
            Ok(State::Row) => Some(read_kv(&self.0)),
            Err(err) => Some(Err(miette!(err))),
        }
    }
}

struct SkipIter<'l> {
    stmt: Statement<'l>,
    valid_at: ValidityTs,
    next_bound: Vec<u8>,
    upper_bound: Vec<u8>,
}

impl<'l> SkipIter<'l> {
    fn next_inner(&mut self) -> Result<Option<Tuple>> {
        loop {
            self.stmt.reset().into_diagnostic()?;
            self.stmt
                .bind((1, &self.next_bound as &[u8]))
                .into_diagnostic()?;
            self.stmt
                .bind((2, &self.upper_bound as &[u8]))
                .into_diagnostic()?;

            match self.stmt.next().into_diagnostic()? {
                State::Done => return Ok(None),
                State::Row => {
                    let k = self.stmt.read::<Vec<u8>, _>(0).into_diagnostic()?;
                    let (ret, nxt_bound) = check_key_for_validity(&k, self.valid_at, None);
                    self.next_bound = nxt_bound;
                    if let Some(mut tup) = ret {
                        let v = self.stmt.read::<Vec<u8>, _>(1).into_diagnostic()?;
                        extend_tuple_from_v(&mut tup, &v);
                        return Ok(Some(tup));
                    }
                }
            }
        }
    }
}

impl<'l> Iterator for SkipIter<'l> {
    type Item = Result<Tuple>;

    fn next(&mut self) -> Option<Self::Item> {
        swap_option_result(self.next_inner())
    }
}