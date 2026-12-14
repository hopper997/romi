//! SQLite 持久化。照搬 Maccy 的两表结构：一条历史 = 一行 items + 多行 contents（原始格式字节）。

use rusqlite::{Connection, params};
use std::path::Path;

use crate::utils::checked;

pub struct Item {
    pub id: i64,
    pub hash: i64,
    pub pinned: bool,
    pub first_copied_at: i64,
    pub last_copied_at: i64,
    pub num_copies: i64,
    /// 列表显示用的短文本，入库时算好，列表不必碰 BLOB
    pub title: Option<String>,
    /// Text / Image / Files，决定列表行怎么画
    pub kind: String,
}

pub struct Db(Connection);

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let c = Connection::open(path).inspect_err(|e| log::error!("开库失败 {e}"))?;
        c.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS items (
               id              INTEGER PRIMARY KEY,
               hash            INTEGER NOT NULL,
               pinned          INTEGER NOT NULL DEFAULT 0,
               first_copied_at INTEGER NOT NULL,
               last_copied_at  INTEGER NOT NULL,
               num_copies      INTEGER NOT NULL DEFAULT 1,
               title           TEXT,
               kind            TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS contents (
               id      INTEGER PRIMARY KEY,
               item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
               format  TEXT NOT NULL,
               value   BLOB NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_contents_item ON contents(item_id);
             CREATE INDEX IF NOT EXISTS idx_items_hash    ON items(hash);
             CREATE TABLE IF NOT EXISTS settings (
               key   TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );",
        )
        .inspect_err(|e| log::error!("建表失败 {e}"))?;
        Ok(Self(c))
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        match self
            .0
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        {
            Ok(v) => Some(v),
            // 没设过这个键是正常的（首次启动 / 用默认值），不算错误
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => {
                log::error!("读设置 {key} 失败: {e}");
                None
            }
        }
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        checked(format!("存设置 {key}"), self.set_setting_inner(key, value))
    }

    fn set_setting_inner(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.0.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// 写入一条历史，返回 id。contents 是同一份内容的多种表示，原样存字节。
    pub fn insert(&self, it: &Item, contents: &[(String, Vec<u8>)]) -> rusqlite::Result<i64> {
        checked("写入历史".to_string(), self.insert_inner(it, contents))
    }

    fn insert_inner(&self, it: &Item, contents: &[(String, Vec<u8>)]) -> rusqlite::Result<i64> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO items (hash, pinned, first_copied_at, last_copied_at, num_copies, title, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                it.hash,
                it.pinned,
                it.first_copied_at,
                it.last_copied_at,
                it.num_copies,
                it.title,
                it.kind
            ],
        )?;
        let id = tx.last_insert_rowid();
        for (format, value) in contents {
            tx.execute(
                "INSERT INTO contents (item_id, format, value) VALUES (?1, ?2, ?3)",
                params![id, format, value],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// 列表用：pinned 优先，其余按最近复制倒序。不读 BLOB。
    pub fn list(&self) -> rusqlite::Result<Vec<Item>> {
        checked("读历史列表".to_string(), self.list_inner())
    }

    fn list_inner(&self) -> rusqlite::Result<Vec<Item>> {
        let mut st = self.0.prepare(
            "SELECT id, hash, pinned, first_copied_at, last_copied_at, num_copies, title, kind
             FROM items ORDER BY pinned DESC, last_copied_at DESC",
        )?;
        let rows = st.query_map([], row_to_item)?.collect();
        rows
    }

    /// 取一条的全部原始表示，写回剪贴板时用。
    pub fn contents(&self, item_id: i64) -> rusqlite::Result<Vec<(String, Vec<u8>)>> {
        checked(format!("读内容 id={item_id}"), self.contents_inner(item_id))
    }

    fn contents_inner(&self, item_id: i64) -> rusqlite::Result<Vec<(String, Vec<u8>)>> {
        let mut st = self
            .0
            .prepare("SELECT format, value FROM contents WHERE item_id = ?1")?;
        let rows = st
            .query_map([item_id], |r| {
                Ok((r.get("format")?, r.get("value")?))
            })?
            .collect();
        rows
    }

    /// 只取某一种格式（图片缩略图懒加载用，避免搬走整条的全部字节）
    pub fn content(&self, item_id: i64, format: &str) -> rusqlite::Result<Option<Vec<u8>>> {
        checked(
            format!("读表示 id={item_id} {format}"),
            self.content_inner(item_id, format),
        )
    }

    fn content_inner(&self, item_id: i64, format: &str) -> rusqlite::Result<Option<Vec<u8>>> {
        self.0
            .query_row(
                "SELECT value FROM contents WHERE item_id = ?1 AND format = ?2 LIMIT 1",
                params![item_id, format],
                |r| r.get(0),
            )
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })
    }

    pub fn find_by_hash(&self, hash: i64) -> rusqlite::Result<Option<Item>> {
        checked(format!("查 hash {hash}"), self.find_by_hash_inner(hash))
    }

    fn find_by_hash_inner(&self, hash: i64) -> rusqlite::Result<Option<Item>> {
        self.0
            .query_row(
                "SELECT id, hash, pinned, first_copied_at, last_copied_at, num_copies, title, kind
                 FROM items WHERE hash = ?1 LIMIT 1",
                [hash],
                row_to_item,
            )
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })
    }

    /// 重复复制：不新增条目，只刷新时间和计数
    pub fn touch(&self, id: i64, now: i64) -> rusqlite::Result<()> {
        checked(format!("刷新时间 id={id}"), self.touch_inner(id, now))
    }

    fn touch_inner(&self, id: i64, now: i64) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE items SET last_copied_at = ?2, num_copies = num_copies + 1 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(())
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> rusqlite::Result<()> {
        checked(format!("置顶 id={id} → {pinned}"), self.set_pinned_inner(id, pinned))
    }

    fn set_pinned_inner(&self, id: i64, pinned: bool) -> rusqlite::Result<()> {
        self.0.execute(
            "UPDATE items SET pinned = ?2 WHERE id = ?1",
            params![id, pinned],
        )?;
        Ok(())
    }

    /// contents 由外键级联删除，图片字节跟着走
    pub fn delete(&self, id: i64) -> rusqlite::Result<()> {
        checked(
            format!("删除 id={id}"),
            self.0
                .execute("DELETE FROM items WHERE id = ?1", [id])
                .map(|_| ()),
        )
    }

    pub fn clear_unpinned(&self) -> rusqlite::Result<()> {
        checked(
            "清空非置顶".to_string(),
            self.0
                .execute("DELETE FROM items WHERE pinned = 0", [])
                .map(|_| ()),
        )
    }

    /// 淘汰最老的非置顶条目，返回删掉的 id。pinned 不占 limit 额度。
    pub fn trim(&self, limit: usize) -> rusqlite::Result<Vec<i64>> {
        checked(format!("淘汰到 {limit} 条"), self.trim_inner(limit))
    }

    fn trim_inner(&self, limit: usize) -> rusqlite::Result<Vec<i64>> {
        let mut st = self.0.prepare(
            "SELECT id FROM items WHERE pinned = 0
             ORDER BY last_copied_at DESC LIMIT -1 OFFSET ?1",
        )?;
        let ids: Vec<i64> = st
            .query_map([limit as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in &ids {
            self.delete(*id)?;
        }
        Ok(ids)
    }
}

fn row_to_item(r: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    // 按列名取，不按位置：SELECT 的列序变了也不会静默错位
    Ok(Item {
        id: r.get("id")?,
        hash: r.get("hash")?,
        pinned: r.get("pinned")?,
        first_copied_at: r.get("first_copied_at")?,
        last_copied_at: r.get("last_copied_at")?,
        num_copies: r.get("num_copies")?,
        title: r.get("title")?,
        kind: r.get("kind")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(hash: i64, at: i64) -> Item {
        Item {
            id: 0,
            hash,
            pinned: false,
            first_copied_at: at,
            last_copied_at: at,
            num_copies: 1,
            title: Some(format!("t{hash}")),
            kind: "Text".into(),
        }
    }

    #[test]
    fn test_cascade_delete_order_trim() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        let a = db
            .insert(
                &item(1, 100),
                &[("public.utf8-plain-text".into(), b"a".to_vec())],
            )
            .unwrap();
        let b = db
            .insert(
                &item(2, 200),
                &[
                    ("public.utf8-plain-text".into(), b"b".to_vec()),
                    ("public.html".into(), b"<b>b</b>".to_vec()),
                ],
            )
            .unwrap();

        // 保真：两种表示都原样存下来了
        assert_eq!(db.contents(b).unwrap().len(), 2);
        assert_eq!(
            db.list().unwrap().iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![b, a]
        );

        // 置顶跳到最前，且不占淘汰额度
        db.set_pinned(a, true).unwrap();
        assert_eq!(db.list().unwrap()[0].id, a);
        let c = db
            .insert(&item(3, 300), &[("x".into(), b"c".to_vec())])
            .unwrap();
        assert!(db.trim(1).unwrap().contains(&b));
        assert_eq!(
            db.list().unwrap().iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![a, c]
        );

        // 级联：删条目后 contents 一行不剩
        db.delete(a).unwrap();
        assert!(db.contents(a).unwrap().is_empty());
        assert_eq!(db.content(c, "x").unwrap().unwrap(), b"c");
        assert!(db.content(c, "不存在").unwrap().is_none());

        db.touch(c, 999).unwrap();
        let it = db.find_by_hash(3).unwrap().unwrap();
        assert_eq!((it.last_copied_at, it.num_copies), (999, 2));
        assert!(db.find_by_hash(42).unwrap().is_none());

        db.clear_unpinned().unwrap();
        assert!(db.list().unwrap().is_empty());

        assert_eq!(db.setting("theme"), None);
        db.set_setting("theme", "dark").unwrap();
        db.set_setting("theme", "light").unwrap(); // 覆盖而不是插第二行
        assert_eq!(db.setting("theme").as_deref(), Some("light"));
    }
}
