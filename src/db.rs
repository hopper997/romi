use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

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

/// items 的列清单，`row_to_item` 按列名取，两处 SELECT 共用一份
const ITEM_COLS: &str =
    "id, hash, pinned, first_copied_at, last_copied_at, num_copies, title, kind";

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
        // 没设过这个键是正常的（首次启动 / 用默认值），optional() 已把它算成 None
        self.0
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .inspect_err(|e| log::error!("读设置 {key} 失败: {e}"))
            .unwrap_or(None)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.0
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map(|_| ())
            .inspect_err(|e| log::error!("存设置 {key} 失败: {e}"))
    }

    /// 写入一条历史，返回 id。contents 是同一份内容的多种表示，原样存字节。
    pub fn insert(&self, it: &Item, contents: &[(String, Vec<u8>)]) -> rusqlite::Result<i64> {
        self.insert_inner(it, contents)
            .inspect_err(|e| log::error!("写入历史失败: {e}"))
    }

    /// 多条语句 + 事务，拆出来才能让中途 `?` 的失败也走到日志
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
        self.list_inner()
            .inspect_err(|e| log::error!("读历史列表失败: {e}"))
    }

    fn list_inner(&self) -> rusqlite::Result<Vec<Item>> {
        let mut st = self.0.prepare(&format!(
            "SELECT {ITEM_COLS} FROM items ORDER BY pinned DESC, last_copied_at DESC"
        ))?;
        st.query_map([], row_to_item)?.collect()
    }

    /// 取一条的全部原始表示，写回剪贴板时用。
    pub fn contents(&self, item_id: i64) -> rusqlite::Result<Vec<(String, Vec<u8>)>> {
        self.contents_inner(item_id)
            .inspect_err(|e| log::error!("读内容 id={item_id} 失败: {e}"))
    }

    fn contents_inner(&self, item_id: i64) -> rusqlite::Result<Vec<(String, Vec<u8>)>> {
        let mut st = self
            .0
            .prepare("SELECT format, value FROM contents WHERE item_id = ?1")?;
        st.query_map([item_id], |r| Ok((r.get("format")?, r.get("value")?)))?
            .collect()
    }

    /// 只取某一种格式（图片缩略图懒加载用，避免搬走整条的全部字节）
    pub fn content(&self, item_id: i64, format: &str) -> rusqlite::Result<Option<Vec<u8>>> {
        self.0
            .query_row(
                "SELECT value FROM contents WHERE item_id = ?1 AND format = ?2 LIMIT 1",
                params![item_id, format],
                |r| r.get(0),
            )
            .optional()
            .inspect_err(|e| log::error!("读表示 id={item_id} {format} 失败: {e}"))
    }

    pub fn find_by_hash(&self, hash: i64) -> rusqlite::Result<Option<Item>> {
        self.0
            .query_row(
                &format!("SELECT {ITEM_COLS} FROM items WHERE hash = ?1 LIMIT 1"),
                [hash],
                row_to_item,
            )
            .optional()
            .inspect_err(|e| log::error!("查 hash {hash} 失败: {e}"))
    }

    /// 重复复制：不新增条目，只刷新时间和计数
    pub fn touch(&self, id: i64, now: i64) -> rusqlite::Result<()> {
        self.0
            .execute(
                "UPDATE items SET last_copied_at = ?2, num_copies = num_copies + 1 WHERE id = ?1",
                params![id, now],
            )
            .map(|_| ())
            .inspect_err(|e| log::error!("刷新时间 id={id} 失败: {e}"))
    }

    /// 从历史取用一次：只刷新时间把它排到最前，**不加 num_copies** ——
    /// 取用不算一次新复制（见 store 的 from_history 不变量）。
    pub fn bump(&self, id: i64, now: i64) -> rusqlite::Result<()> {
        self.0
            .execute(
                "UPDATE items SET last_copied_at = ?2 WHERE id = ?1",
                params![id, now],
            )
            .map(|_| ())
            .inspect_err(|e| log::error!("提升 id={id} 失败: {e}"))
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> rusqlite::Result<()> {
        self.0
            .execute(
                "UPDATE items SET pinned = ?2 WHERE id = ?1",
                params![id, pinned],
            )
            .map(|_| ())
            .inspect_err(|e| log::error!("置顶 id={id} → {pinned} 失败: {e}"))
    }

    /// contents 由外键级联删除，图片字节跟着走
    pub fn delete(&self, id: i64) -> rusqlite::Result<()> {
        self.0
            .execute("DELETE FROM items WHERE id = ?1", [id])
            .map(|_| ())
            .inspect_err(|e| log::error!("删除 id={id} 失败: {e}"))
    }

    pub fn clear_unpinned(&self) -> rusqlite::Result<()> {
        self.0
            .execute("DELETE FROM items WHERE pinned = 0", [])
            .map(|_| ())
            .inspect_err(|e| log::error!("清空非置顶失败: {e}"))
    }

    /// 淘汰最老的非置顶条目，返回删掉的 id。pinned 不占 limit 额度。
    pub fn trim(&self, limit: usize) -> rusqlite::Result<Vec<i64>> {
        self.trim_inner(limit)
            .inspect_err(|e| log::error!("淘汰到 {limit} 条失败: {e}"))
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
