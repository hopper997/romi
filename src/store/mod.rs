//! 历史的内存模型与策略：去重、淘汰、置顶、搜索、预览派生。
//! 不碰 SQL（那在 db.rs），不碰 UI。这里的每个函数都能用 `cargo test` 单独验证。
//!
//! 契约测试在文件末尾，改这里的逻辑前先跑 `cargo test`。

use crate::db::{Db, Item};
pub use preview::{Preview, preview};

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

mod preview;

/// 非置顶条目的默认上限。置顶不占这个额度。
pub const DEFAULT_LIMIT: usize = 200;
/// 可配置的上界。再大列表和全量重读的开销就不划算了。
pub const MAX_LIMIT: usize = 500;

/// 托盘里可选的保留条数。策略候选值属于 store，UI 只负责画。
pub const LIMIT_CHOICES: &[usize] = &[100, 200, 300, 500];

/// title 最多留多少个字符（Maccy 用 203，我们取整）
pub const TITLE_MAX: usize = 200;

/// 内容指纹，用于去重。
/// 要求：**与格式顺序无关** —— 同样几份表示，枚举顺序不同也要得到同一个 hash，
/// 否则同一次复制会被当成两条。（提示：先按 format 排序再喂给 hasher）
///
/// ponytail: DefaultHasher 的算法不保证跨 Rust 版本稳定，升级编译器后旧条目可能匹配不上，
/// 后果只是多出一条重复，不会损坏数据。真在意就换 blake3。
pub fn hash_of(contents: &[(String, Vec<u8>)]) -> i64 {
    let mut sorted: Vec<_> = contents.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut h = DefaultHasher::new();
    for (format, bytes) in sorted {
        format.hash(&mut h);
        bytes.hash(&mut h);
    }
    h.finish() as i64
}

/// 两次捕获是不是同一条内容。**比实质，不比派生表示。**
/// 同一个文件复制两次，Finder 附带的东西会抖（utf16 由系统桥接、文件图标延迟提供），
/// 全量 hash 就跟着变 —— 列表里于是堆出一片标题完全相同的行，鼠标极易指错，
/// 指到那条「内容就是文件名文本」的，粘出来自然只有文件名。
/// 判据沿用 preview 的优先级：文件比路径集合，图片比 PNG 字节，文本比文本。
pub fn is_duplicate(a: &[(String, Vec<u8>)], b: &[(String, Vec<u8>)]) -> bool {
    let (pa, pb) = (preview(a), preview(b));
    if pa.kind() != pb.kind() {
        return false;
    }
    match (pa, pb) {
        (Preview::Files(mut x), Preview::Files(mut y)) => {
            x.sort();
            y.sort();
            x == y
        }
        (Preview::Image(x), Preview::Image(y)) => x == y,
        (Preview::Text(x), Preview::Text(y)) => x == y,
        _ => false,
    }
}

/// 把库里已有的重复条目合并掉，返回删掉的条数。
/// `is_duplicate` 只拦住新的重复，之前堆出来的同名行还在列表里 —— 那些行标题一样、
/// 只有时间不同，正是「指错行把文件粘成文件名」的来源。
/// 保留每组里最新的那条；**置顶的一律不动**（用户钉住的东西不能替他删）。
/// 只处理 Files：它的 title 是文件名，候选筛得准。图片 title 是 None，会退化成
/// 全表两两比 PNG 字节，代价不划算，而图片的 PNG 稳定本来就不堆重复。
pub fn dedup_files(db: &Db) -> Result<usize> {
    let items = db.list()?;
    let mut kept: Vec<(i64, Vec<String>)> = Vec::new();
    let mut drop: Vec<i64> = Vec::new();
    for it in items.iter().filter(|i| i.kind == "Files" && !i.pinned) {
        let Ok(c) = db.contents(it.id) else { continue };
        let Preview::Files(mut paths) = preview(&c) else {
            continue;
        };
        paths.sort();
        // items 已按最近复制倒序，先遇到的就是该留的那条
        if kept.iter().any(|(_, p)| *p == paths) {
            drop.push(it.id);
        } else {
            kept.push((it.id, paths));
        }
    }
    for id in &drop {
        db.delete(*id)?;
    }
    Ok(drop.len())
}

pub struct History {
    /// 已排好序：pinned 优先，其余 last_copied_at 倒序。UI 直接照着画。
    pub items: Vec<Item>,
    pub limit: usize,
}

type Result<T> = rusqlite::Result<T>;

impl History {
    /// 启动时从库里加载。db.list() 已经排好序了。
    pub fn load(db: &Db) -> Result<Self> {
        Ok(Self {
            items: db.list()?,
            limit: DEFAULT_LIMIT,
        })
    }

    /// 捕获一次复制，返回条目 id。
    /// 步骤：算 hash → 库里有同样的就 touch（刷新时间+计数），没有就 insert → trim 到 limit
    ///       → 重新加载 self.items。
    /// insert 时的 title / kind 从 preview() 派生，first/last_copied_at 都用 now。
    ///
    /// ponytail: 每次变更全量重读 db.list()。200 条元数据是微秒级，
    /// 换来的是不用手写增量排序（置顶/时间/淘汰三处都要重排，容易漏）。几千条再改增量。
    pub fn capture(&mut self, db: &Db, contents: Vec<(String, Vec<u8>)>, now: i64) -> Result<i64> {
        let hash = hash_of(&contents);
        let id = match db.find_by_hash(hash)? {
            Some(existing) => {
                log::debug!("hash 命中 id={}，刷新时间", existing.id);
                db.touch(existing.id, now)?;
                existing.id
            }
            None => {
                let p = preview(&contents);
                // hash miss 不等于新内容：派生表示抖一下 hash 就变。同 kind 同 title
                // 的候选再按实质内容比一遍，同一个文件才不会在列表里堆成好几行。
                // ponytail: 候选靠 kind+title 筛。图片 title 是 None，会遍历所有图片条目，
                // 但图片的 PNG 字节稳定、极少 hash miss；真成瓶颈再给图片存一列内容指纹。
                let dup = self
                    .items
                    .iter()
                    .filter(|it| it.kind == p.kind() && it.title == p.title())
                    .find_map(|it| {
                        db.contents(it.id)
                            .ok()
                            .filter(|c| is_duplicate(c, &contents))
                            .map(|_| it.id)
                    });
                match dup {
                    Some(id) => {
                        // hash 变了但实质内容相同：派生表示抖动，合并而不是新增一行
                        log::info!("内容相同，合并到 id={id} kind={}", p.kind());
                        db.touch(id, now)?;
                        id
                    }
                    None => {
                        // 只记 kind 与规模，title 是内容前 200 字，不进日志
                        log::info!(
                            "新条目 kind={} 表示={} 字节={}",
                            p.kind(),
                            contents.len(),
                            contents.iter().map(|(_, b)| b.len()).sum::<usize>()
                        );
                        db.insert(
                            &Item {
                                id: 0,
                                hash,
                                pinned: false,
                                first_copied_at: now,
                                last_copied_at: now,
                                num_copies: 1,
                                title: p.title(),
                                kind: p.kind().into(),
                            },
                            &contents,
                        )?
                    }
                }
            }
        };
        let dropped = db.trim(self.limit)?;
        if !dropped.is_empty() {
            log::info!("超上限 {}，淘汰 {} 条", self.limit, dropped.len());
        }
        self.reload(db)?;
        Ok(id)
    }

    /// 从库里重读内存列表。主循环捕获后、或改了上限淘汰后都要调 ——
    /// 内存列表和库是两份，只改库不重读会让界面停在旧数据上。
    pub fn reload(&mut self, db: &Db) -> Result<()> {
        self.items = db.list()?;
        Ok(())
    }

    /// 改上限：clamp、存设置、立即淘汰、重读列表。
    /// 上限是 History 的策略字段，改它的整套动作就该在这里，
    /// 不该让 UI 自己拼 set_setting + trim + list 三步 SQL。
    pub fn set_limit(&mut self, db: &Db, n: usize) -> Result<()> {
        self.limit = n.clamp(1, MAX_LIMIT);
        db.set_setting("limit", &self.limit.to_string())?;
        let dropped = db.trim(self.limit)?;
        log::info!("上限改为 {}，淘汰 {} 条", self.limit, dropped.len());
        self.reload(db)
    }

    /// 读上限设置。非法或缺失就回默认值。
    /// 放在这里而不是 ui.rs：主循环启动时也要读它，配置读取不该反向依赖 UI 层。
    pub fn read_limit(db: &Db) -> usize {
        db.setting("limit")
            .and_then(|v| v.parse::<usize>().ok())
            .map(|n| n.clamp(1, MAX_LIMIT))
            .unwrap_or(DEFAULT_LIMIT)
    }

    /// 从历史取用后把它排到最前（置顶仍在上面，排序由 db.list 保证）。
    /// 只动 last_copied_at，不碰 contents，也不加复制次数。
    pub fn promote(&mut self, db: &Db, id: i64, now: i64) -> Result<()> {
        db.bump(id, now)?;
        log::info!("取用后提到最前 id={id}");
        self.reload(db)
    }

    pub fn toggle_pin(&mut self, db: &Db, id: i64) -> Result<()> {
        let pinned = self
            .items
            .iter()
            .find(|i| i.id == id)
            .map_or(false, |i| !i.pinned);
        db.set_pinned(id, pinned)?;
        log::info!("置顶 id={id} → {pinned}");
        self.reload(db)
    }

    pub fn remove(&mut self, db: &Db, id: i64) -> Result<()> {
        db.delete(id)?;
        log::info!("删除 id={id}");
        self.reload(db)
    }

    /// 清空历史，但**保留置顶条目**（db.clear_unpinned 就是这个语义）
    pub fn clear(&mut self, db: &Db) -> Result<()> {
        let before = self.items.len();
        db.clear_unpinned()?;
        self.reload(db)?;
        log::info!("清空历史：{} → {} 条（置顶保留）", before, self.items.len());
        Ok(())
    }

    /// 过滤列表。query 为空返回全部；否则大小写不敏感地匹配 title。
    /// 保持 self.items 原有顺序，不要重排。
    pub fn search(&self, query: &str) -> Vec<&Item> {
        let q = query.trim().to_lowercase();
        self.items
            .iter()
            .filter(|i| {
                q.is_empty() || i.title.as_deref().unwrap_or("").to_lowercase().contains(&q)
            })
            .collect()
    }
}

// ===================== 以下是契约测试，别改 =====================
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn text(s: &str) -> (String, Vec<u8>) {
        ("public.utf8-plain-text".into(), s.as_bytes().to_vec())
    }
    fn db() -> Db {
        Db::open(Path::new(":memory:")).unwrap()
    }

    /// 上限策略：读库时 clamp、改值时立刻淘汰并重读、非法值回默认。
    #[test]
    fn test_set_limit_persists_trims_and_reloads() {
        let db = db();
        let mut h = History::load(&db).unwrap();
        for i in 0..5 {
            h.capture(&db, vec![text(&format!("t{i}"))], i as i64)
                .unwrap();
        }
        assert_eq!(h.items.len(), 5);

        // 超出上界夹到 MAX_LIMIT，低于下界夹到 1
        h.set_limit(&db, MAX_LIMIT + 100).unwrap();
        assert_eq!(h.limit, MAX_LIMIT);
        h.set_limit(&db, 2).unwrap();
        assert_eq!(h.limit, 2);
        // 库淘汰了，内存列表必须跟着短，否则界面还挂着被淘汰的行
        assert_eq!(h.items.len(), 2);
        assert_eq!(db.list().unwrap().len(), 2);
        // 存下来了，下次启动读得到
        assert_eq!(History::read_limit(&db), 2);

        h.set_limit(&db, 0).unwrap();
        assert_eq!(h.limit, 1);
        assert_eq!(h.items.len(), 1);
    }

    #[test]
    fn test_read_limit_defaults_and_clamps() {
        let db = db();
        assert_eq!(History::read_limit(&db), DEFAULT_LIMIT);
        db.set_setting("limit", "not a number").unwrap();
        assert_eq!(History::read_limit(&db), DEFAULT_LIMIT);
        db.set_setting("limit", "99999").unwrap();
        assert_eq!(History::read_limit(&db), MAX_LIMIT);
        db.set_setting("limit", "0").unwrap();
        assert_eq!(History::read_limit(&db), 1);
    }

    /// reload 的契约：库变了内存就得跟着变（主循环捕获后走这条）。
    #[test]
    fn test_reload_picks_up_external_writes() {
        let db = db();
        let mut h = History::load(&db).unwrap();
        assert!(h.items.is_empty());
        // 绕过 h 直接写库，模拟主循环那条连接
        let mut other = History::load(&db).unwrap();
        other.capture(&db, vec![text("外部写入")], 1).unwrap();
        assert!(h.items.is_empty(), "没 reload 前不该看见");
        h.reload(&db).unwrap();
        assert_eq!(h.items.len(), 1);
    }

    #[test]
    fn test_hash_is_order_independent() {
        let a = vec![text("hi"), ("public.html".into(), b"<b>hi</b>".to_vec())];
        let mut b = a.clone();
        b.reverse();
        assert_eq!(hash_of(&a), hash_of(&b));
        assert_ne!(hash_of(&a), hash_of(&[text("ho")]));
    }

    /// 合并已有重复：同路径的留最新一条，不同路径的同名文件要留，置顶的不动。
    /// 直接 insert 绕过 capture 的去重，模拟旧版本在库里堆出来的行。
    #[test]
    fn test_dedup_files_merges_existing() {
        let db = db();
        let f = |path: &str| {
            vec![
                ("public.utf8-plain-text".to_string(), b"a.pdf".to_vec()),
                ("public.file-url".to_string(), path.as_bytes().to_vec()),
            ]
        };
        let seed = |hash: i64, at: i64, path: &str, pinned: bool| {
            db.insert(
                &crate::db::Item {
                    id: 0,
                    hash,
                    pinned,
                    first_copied_at: at,
                    last_copied_at: at,
                    num_copies: 1,
                    title: Some("a.pdf".into()),
                    kind: "Files".into(),
                },
                &f(path),
            )
            .unwrap()
        };
        let old = seed(1, 100, "/tmp/a.pdf", false);
        let newest = seed(2, 300, "/tmp/a.pdf", false);
        let mid = seed(3, 200, "/tmp/a.pdf", false);
        let other = seed(4, 50, "/tmp/x/a.pdf", false);
        let pinned = seed(5, 10, "/tmp/a.pdf", true);

        assert_eq!(dedup_files(&db).unwrap(), 2, "三条同路径只该留一条");
        let left: Vec<i64> = db.list().unwrap().iter().map(|i| i.id).collect();
        assert!(left.contains(&newest), "留下的必须是最新那条");
        assert!(!left.contains(&old) && !left.contains(&mid));
        assert!(left.contains(&other), "不同路径的同名文件不能删");
        assert!(left.contains(&pinned), "置顶的一律不动");
    }

    /// 同一个文件两次复制，派生表示抖动不该新增条目；不同路径的同名文件、
    /// 以及「内容就是文件名」的纯文本，都必须各算一条。
    #[test]
    fn test_dedup_ignores_derived_representations() {
        let db = db();
        let mut h = History::load(&db).unwrap();
        let file = |path: &str, extra: bool| {
            let mut v = vec![
                ("public.utf8-plain-text".to_string(), b"a.pdf".to_vec()),
                ("public.file-url".to_string(), path.as_bytes().to_vec()),
            ];
            if extra {
                // Finder 附带的 UTF-16 文件名，系统桥接出来的，有时有有时没有
                v.push((
                    "public.utf16-external-plain-text".to_string(),
                    vec![0xFF, 0xFE, 0x61, 0],
                ));
            }
            v
        };
        let id = h.capture(&db, file("/tmp/a.pdf", false), 100).unwrap();
        let id2 = h.capture(&db, file("/tmp/a.pdf", true), 200).unwrap();
        assert_eq!(id, id2, "同一个文件因派生表示抖动被当成了两条");
        assert_eq!(h.items.len(), 1);
        assert_eq!(h.items[0].num_copies, 2);

        // 同名但不同目录：不能合并
        let other = h.capture(&db, file("/tmp/sub/a.pdf", false), 300).unwrap();
        assert_ne!(id, other);
        // 纯文本的「a.pdf」和文件条目是两回事，合并了就等于把文件粘成文件名
        let plain = h.capture(&db, vec![text("a.pdf")], 400).unwrap();
        assert_ne!(id, plain);
        assert_eq!(h.items.len(), 3);
    }

    #[test]
    fn test_capture_dedup_trim_pin() {
        let db = db();
        let mut h = History::load(&db).unwrap();
        assert!(h.items.is_empty());
        h.limit = 2;

        let id = h.capture(&db, vec![text("a")], 100).unwrap();
        // 同内容再来一次：不新增，只刷新
        let id2 = h.capture(&db, vec![text("a")], 500).unwrap();
        assert_eq!(id, id2);
        assert_eq!(h.items.len(), 1);
        assert_eq!((h.items[0].last_copied_at, h.items[0].num_copies), (500, 2));

        h.capture(&db, vec![text("b")], 200).unwrap();
        let c = h.capture(&db, vec![text("c")], 300).unwrap();
        // limit=2，淘汰的是 b(200)：a 在 500 又复制过一次，反而最新
        assert_eq!(
            h.items.iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![id2, c]
        );

        // 置顶不占额度：钉住 c，再灌两条，c 必须还在且排第一
        h.toggle_pin(&db, c).unwrap();
        assert_eq!(h.items[0].id, c);
        h.capture(&db, vec![text("d")], 400).unwrap();
        h.capture(&db, vec![text("e")], 500).unwrap();
        assert_eq!(h.items.len(), 3);
        assert_eq!(h.items[0].id, c);

        // 清空保留置顶
        h.clear(&db).unwrap();
        assert_eq!(h.items.iter().map(|i| i.id).collect::<Vec<_>>(), vec![c]);

        h.remove(&db, c).unwrap();
        assert!(h.items.is_empty());
    }

    /// 从历史取用：提到最前，但置顶仍在上面，且不算一次新复制。
    #[test]
    fn test_promote_moves_to_front() {
        let db = db();
        let mut h = History::load(&db).unwrap();
        let a = h.capture(&db, vec![text("a")], 100).unwrap();
        let b = h.capture(&db, vec![text("b")], 200).unwrap();
        let c = h.capture(&db, vec![text("c")], 300).unwrap();
        h.toggle_pin(&db, b).unwrap();
        assert_eq!(
            h.items.iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![b, c, a]
        );

        h.promote(&db, a, 400).unwrap();
        assert_eq!(
            h.items.iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![b, a, c]
        );
        assert_eq!(h.items[1].num_copies, 1, "取用不该虚增复制次数");
        // 置顶的取用后仍在置顶区，不会掉到非置顶下面
        h.promote(&db, b, 500).unwrap();
        assert_eq!(h.items[0].id, b);
    }

    #[test]
    fn test_search_case_insensitive_and_stable() {
        let db = db();
        let mut h = History::load(&db).unwrap();
        h.capture(&db, vec![text("Hello World")], 100).unwrap();
        h.capture(&db, vec![text("goodbye")], 200).unwrap();

        assert_eq!(h.search("").len(), 2);
        assert_eq!(h.search("hello").len(), 1);
        assert_eq!(h.search("HELLO")[0].title.as_deref(), Some("Hello World"));
        // 保序：goodbye 更近，空查询时排前面
        assert_eq!(h.search("")[0].title.as_deref(), Some("goodbye"));
        assert!(h.search("不存在").is_empty());
    }
}
