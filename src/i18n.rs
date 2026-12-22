//! 界面语言：中 / 英两张静态表，跟随系统语言（zh* → 中文，其余一律英文），
//! 设置页手动选择后固定为用户选择（settings 表 lang 键）。
//! 日志与 panic 文案不翻译 —— 那是给排查用的，保持中文（见 CLAUDE.md）。

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang {
    Zh,
    En,
}

/// 全部界面文案。加字段时两张表都要补 —— 少一个字段编译不过，不会漏翻。
pub struct Strings {
    pub search_placeholder: &'static str,
    pub empty: &'static str,
    pub copy: &'static str,
    pub pin: &'static str,
    pub delete: &'static str,
    pub image: &'static str,
    pub tab_recent: &'static str,
    pub tab_settings: &'static str,
    /// {} 占位条数，调用点 replace
    pub recent_count: &'static str,
    pub clear: &'static str,
    pub keep_pinned: &'static str,
    pub limit: &'static str,
    pub limit_hint: &'static str,
    pub language: &'static str,
    pub autostart: &'static str,
    pub hotkey: &'static str,
    pub dark: &'static str,
    pub open_history: &'static str,
    pub quit: &'static str,
    // 托盘原生菜单（现在不弹，构建时仍按当前语言取词）
    pub menu_show: &'static str,
    pub menu_clear: &'static str,
    pub menu_theme: &'static str,
    pub menu_quit: &'static str,
    /// {} 占位条数
    pub menu_limit_item: &'static str,
}

static ZH: Strings = Strings {
    search_placeholder: "搜索剪贴板历史",
    empty: "剪贴板还是空的",
    copy: "复制",
    pin: "置顶",
    delete: "删除",
    image: "图片",
    tab_recent: "最近",
    tab_settings: "设置",
    recent_count: "共 {} 条 · 点一条即复制",
    clear: "清空历史",
    keep_pinned: "保留置顶",
    limit: "保留条数",
    limit_hint: "置顶不占额度，清空历史也会保留",
    language: "语言",
    autostart: "开机时自动启动",
    hotkey: "唤起剪贴板历史",
    dark: "深色模式",
    open_history: "打开剪贴板历史",
    quit: "退出",
    menu_show: "显示剪贴板历史",
    menu_clear: "清空历史（保留置顶）",
    menu_theme: "切换深色 / 亮色",
    menu_quit: "退出 Romi",
    menu_limit_item: "{} 条",
};

static EN: Strings = Strings {
    search_placeholder: "Search clipboard history",
    empty: "Clipboard is empty",
    copy: "Copy",
    pin: "Pin",
    delete: "Delete",
    image: "Image",
    tab_recent: "Recent",
    tab_settings: "Settings",
    recent_count: "{} items · click to copy",
    clear: "Clear history",
    keep_pinned: "Pinned items are kept",
    limit: "History limit",
    limit_hint: "Pinned items don't count and survive clearing",
    language: "Language",
    autostart: "Launch at login",
    hotkey: "Global hotkey",
    dark: "Dark mode",
    open_history: "Open clipboard history",
    quit: "Quit",
    menu_show: "Show clipboard history",
    menu_clear: "Clear history (keep pinned)",
    menu_theme: "Toggle dark / light",
    menu_quit: "Quit Romi",
    menu_limit_item: "{} items",
};

static LANG: AtomicU8 = AtomicU8::new(0); // 0 = Zh, 1 = En

/// 当前语言的全部文案。渲染时现取，切语言后 notify 即生效。
pub fn s() -> &'static Strings {
    if LANG.load(Ordering::Relaxed) == 1 {
        &EN
    } else {
        &ZH
    }
}

pub fn current() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Zh
    }
}

pub fn set(lang: Lang) {
    LANG.store(if lang == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

/// 系统语言标签 → 界面语言：zh 开头（zh-CN / zh-TW / zh-Hans…）都算中文，其余英文。
pub fn from_tag(tag: &str) -> Lang {
    if tag.to_ascii_lowercase().starts_with("zh") {
        Lang::Zh
    } else {
        Lang::En
    }
}

/// 启动时定语言：用户选过（settings.lang）就用用户的，否则跟随系统。
/// 自己开一个 Db 连接读完即放 —— 主循环和窗口各自另有连接，WAL 下互不碍事。
pub fn init(db_path: &std::path::Path) {
    let saved = crate::db::Db::open(db_path)
        .ok()
        .and_then(|db| db.setting("lang"));
    let lang = match saved.as_deref() {
        Some("zh") => Lang::Zh,
        Some("en") => Lang::En,
        _ => from_tag(&sys_locale::get_locale().unwrap_or_default()),
    };
    set(lang);
    log::info!("界面语言 {lang:?}（用户设置={saved:?}）");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 语言判定 + 存取往返。全局状态，一个测试内顺序做完，不拆多个免得天程互相踩。
    #[test]
    fn test_lang_resolution_and_roundtrip() {
        assert_eq!(from_tag("zh-CN"), Lang::Zh);
        assert_eq!(from_tag("zh-Hans-CN"), Lang::Zh);
        assert_eq!(from_tag("ZH-TW"), Lang::Zh);
        assert_eq!(from_tag("en-US"), Lang::En);
        assert_eq!(from_tag("ja-JP"), Lang::En);
        assert_eq!(from_tag(""), Lang::En);

        set(Lang::En);
        assert_eq!(current(), Lang::En);
        assert_eq!(s().copy, "Copy");
        set(Lang::Zh);
        assert_eq!(current(), Lang::Zh);
        assert_eq!(s().copy, "复制");
        // 模板占位符两张表都在
        assert!(ZH.recent_count.contains("{}") && EN.recent_count.contains("{}"));
    }
}
