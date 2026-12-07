use cozorocks::DbBuilder;
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let mut path = std::env::temp_dir();
        path.push(format!("cozorocks-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn tx_keeps_db_alive_and_range_deletes_are_visible() {
    let dir = TempDir::new("smoke");

    {
        let db = DbBuilder::default()
            .path(dir.path())
            .create_if_missing(true)
            .build()
            .unwrap();

        let mut tx = db.transact().start();
        tx.put(b"a", b"1").unwrap();
        tx.put(b"b", b"2").unwrap();
        tx.commit().unwrap();
        drop(tx);

        // The transaction must keep the database alive after the original
        // handle is dropped.
        let mut tx = db.transact().start();
        drop(db);
        tx.put(b"c", b"3").unwrap();
        tx.commit().unwrap();
        drop(tx);
    }

    {
        let db = DbBuilder::default()
            .path(dir.path())
            .create_if_missing(false)
            .build()
            .unwrap();

        let mut tx = db.transact().start();
        assert_eq!(tx.get(b"c", false).unwrap().unwrap().to_vec(), b"3");
        tx.rollback().unwrap();
        drop(tx);

        db.range_del(b"a", b"c").unwrap();

        let mut tx = db.transact().start();
        assert!(tx.get(b"a", false).unwrap().is_none());
        assert!(tx.get(b"b", false).unwrap().is_none());
        let mut iter = tx.iterator().start();
        iter.seek(b"a");
        assert_eq!(iter.pair().unwrap().unwrap().0, b"c");
        drop(iter);
        tx.rollback().unwrap();
    }
}
