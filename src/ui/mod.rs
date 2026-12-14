//! 弹窗界面。视觉规则全在 theme.rs，这里只组装结构。
//!
//! 结构：搜索条 / 历史列表 / 快捷键页脚。
//! 选中态用中性抬升面 + 2px 强调左轨，不用饱和色整行填充 ——
//! 快速扫读时左轨是精确的视线锚点，色块反而糊成一片。

mod chrome;
mod keys;
mod popup;
mod row;

pub use popup::Popup;

use crate::db::Db;
use crate::theme::{self, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// 悬停提示：标题被 `.truncate()` 截断后，鼠标停一会儿显示完整文案。
///
/// 自绘而不用 `component::Tooltip` —— 那个把内容交给富文本 TextView 渲染，
/// 为一条纯文本不值当，配色也不走 theme.rs 的令牌。
struct Tip(String, Theme);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.1;
        div()
            .m_1()
            .max_w(px(theme::TIP_MAX_W))
            .px_2()
            .py_1()
            .rounded(px(8.))
            .border_1()
            .border_color(t.rule)
            .bg(t.field)
            .text_color(t.ink)
            .text_size(px(theme::TEXT_ROW))
            .shadow_md()
            .child(self.0.clone())
    }
}

pub fn tip_view(text: String, t: Theme, cx: &mut App) -> AnyView {
    cx.new(|_| Tip(text, t)).into()
}

/// 提示里摆的完整文案：items.title 入库时截到了 TITLE_MAX，这里现读原始文本表示。
/// 只在真要弹提示时调用（tooltip 的构造闭包里），列表渲染不碰 BLOB。
/// ponytail: 上限 500 字 —— 再长 gpui 也只能在窗口内显示，不如给个省略号；
/// 要看全文得开独立预览窗，那是另一件事。
pub fn tip_text(db: &Db, id: i64, title: &str) -> String {
    let full = crate::formats::TEXT_FORMATS
        .iter()
        .find_map(|f| db.content(id, f).ok().flatten())
        .map(|b| String::from_utf8_lossy(&b).trim().to_string())
        .filter(|s| !s.is_empty());
    let text = full.unwrap_or_else(|| title.to_string());
    if text.chars().count() > 500 {
        text.chars().take(500).collect::<String>() + "…"
    } else {
        text
    }
}

/// 文案在指定字号/字重下的自然宽度。gpui 不暴露「这行截断了没」，
/// 只能自己量一遍再和可用宽度比 —— 短标题不该弹提示。
pub fn text_w(text: &str, sz: f32, bold: bool, window: &mut Window, cx: &mut App) -> Pixels {
    div()
        .text_size(px(sz))
        .when(bold, |d| d.font_weight(FontWeight::MEDIUM))
        .child(text.to_string())
        .into_any_element()
        .layout_as_root(AvailableSpace::min_size(), window, cx)
        .width
}

actions!(romi, [Copy, Pin, Dismiss, ToggleTheme]);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Copy, Some("Romi")),
        KeyBinding::new("escape", Dismiss, Some("Romi")),
        // Windows 的 platform 修饰键是 Win 键，Ctrl 组合必须绑 ctrl-*，
        // 否则 Ctrl+P 根本不触发（还会误撞 Win+P 的系统投影快捷键）。
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-p", Pin, Some("Romi")),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-shift-l", ToggleTheme, Some("Romi")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-p", Pin, Some("Romi")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-shift-l", ToggleTheme, Some("Romi")),
        // 托盘面板复用同样两个动作，但它没有搜索框，不需要 ⌘⌫ 拦截
        KeyBinding::new("escape", Dismiss, Some("RomiPanel")),
        KeyBinding::new("enter", Copy, Some("RomiPanel")),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::History;
    use std::path::Path;
    // gpui_kit::* 会带进它自己的 #[test] 属性宏，这里要用标准的那个
    use ::core::prelude::v1::test;

    /// 提示要摆完整原文，不是入库时截短的 title；没有文本表示时退回 title。
    #[test]
    fn test_tip_text_reads_full_text_not_short_title() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        let mut h = History::load(&db).unwrap();
        let long = "字".repeat(600);
        h.capture(
            &db,
            vec![("public.utf8-plain-text".into(), long.as_bytes().to_vec())],
            1,
        )
        .unwrap();
        let it = &h.items[0];
        let title = it.title.clone().unwrap();
        assert!(title.chars().count() < long.chars().count());
        let tip = tip_text(&db, it.id, &title);
        assert!(tip.starts_with(&title));
        // 500 字封顶 + 省略号，提示不会无限长
        assert_eq!(tip.chars().count(), 501);
        assert!(tip.ends_with('…'));

        // 图片条目没有文本表示，退回列表上那个标题
        h.capture(&db, vec![("public.png".into(), vec![1, 2, 3])], 2)
            .unwrap();
        let img = h.items.iter().find(|i| i.kind == "Image").unwrap();
        assert_eq!(tip_text(&db, img.id, "图片"), "图片");
    }
}
