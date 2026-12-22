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

/// 把原始 PNG 降采样成缩略图，交给 `ImageSource::Render` 直接画。
///
/// **不能把原图喂给 `ImageSource::Image`**：那条路走 gpui 的 App 级资产缓存
/// （app.rs 的 `asset_entry`），按 id 缓存**解码后的整幅位图且永不淘汰** ——
/// 一张 2940×1724 的截图就是 20MB，窗口关了也不释放，滚几十张就上百 MB。
/// Render 分支不入那个缓存，缓存改挂在 Popup 上，窗口一关就全没了。
///
/// 上限取显示框的 2 倍（Retina 下刚好一像素对一像素），再大纯属浪费。
pub fn thumbnail(png: &[u8]) -> Option<RenderImage> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let (max_w, max_h) = (
        (theme::IMG_MAX_W * 2.) as u32,
        ((theme::IMG_ROW_H - 2. * theme::IMG_PAD) * 2.) as u32,
    );
    let (w, h) = (img.width(), img.height());
    let mut buf = if w > max_w || h > max_h {
        let s = (max_w as f32 / w as f32).min(max_h as f32 / h as f32);
        image::imageops::resize(
            &img,
            ((w as f32 * s) as u32).max(1),
            ((h as f32 * s) as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        img
    };
    // gpui 的 RenderImage 要 BGRA（它自己解码时也是这么原地换的）
    for p in buf.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Some(RenderImage::new(vec![image::Frame::new(buf)]))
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

    /// 缩略图必须降到显示框 2 倍以内，且保持长宽比 —— 原图直接进 gpui 会常驻 20MB/张。
    #[test]
    fn test_thumbnail_downscales_and_keeps_aspect() {
        let big = image::RgbaImage::from_pixel(2940, 1724, image::Rgba([10, 20, 30, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(big)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let t = thumbnail(&png).unwrap();
        let s = t.size(0);
        assert!(s.width.0 <= 500 && s.height.0 <= 148, "没降采样: {s:?}");
        assert!(s.width.0 > 0 && s.height.0 > 0);
        // 长宽比误差在取整范围内
        let r = s.width.0 as f32 / s.height.0 as f32;
        assert!((r - 2940. / 1724.).abs() < 0.05, "比例被拉变形: {r}");
        // 解码后的字节数就是内存占用，必须远小于原图的 20MB
        assert!(t.as_bytes(0).unwrap().len() < 500 * 148 * 4 + 1);

        // 小图不放大
        let small = image::RgbaImage::from_pixel(20, 10, image::Rgba([0, 0, 0, 255]));
        let mut png2 = Vec::new();
        image::DynamicImage::ImageRgba8(small)
            .write_to(
                &mut std::io::Cursor::new(&mut png2),
                image::ImageFormat::Png,
            )
            .unwrap();
        assert_eq!(thumbnail(&png2).unwrap().size(0).width.0, 20);
        // 解不开就退回类型图标，不能 panic
        assert!(thumbnail(&[1, 2, 3]).is_none());
    }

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
