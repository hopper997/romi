//! 托盘图标栅格化 + 菜单构建。菜单项的 id 常量也在这里 ——
//! 谁定义菜单，谁定义它的 id。

use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuItem, Submenu},
};

pub const SHOW: &str = "show";
pub const CLEAR: &str = "clear";
pub const THEME: &str = "theme";
/// 上限菜单项 id 形如 limit:200，主循环按前缀解析
pub const LIMIT_PREFIX: &str = "limit:";
pub use crate::store::LIMIT_CHOICES;
pub const QUIT: &str = "quit";

/// 托盘图标：把 icon/clipboard-list.svg 栅格化成纯黑 + alpha。
///
/// mac 菜单栏必须是 template image —— 系统按亮/暗菜单栏自动反色，
/// 彩色图标在浅色栏上会糊成一团。所以这里丢掉 SVG 原本的颜色，只取形状。
/// 44px / scale 2.0 = 22pt，正好顶到 tray-icon 的 MAX_ICON_HEIGHT，Retina 下不糊。
fn icon() -> Icon {
    const PX: u32 = 44;
    let svg = include_str!("../../icon/clipboard-list.svg").replace("currentColor", "#000000");
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).expect("托盘 SVG 解析失败");
    let mut pm = resvg::tiny_skia::Pixmap::new(PX, PX).expect("分配 pixmap 失败");
    let s = PX as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(s, s),
        &mut pm.as_mut(),
    );
    // take_demultiplied：tray-icon 要的是直白 RGBA，不是预乘的
    Icon::from_rgba_with_scale(pm.take_demultiplied(), PX, PX, 2.0).expect("图标数据非法")
}

/// 返回的 TrayIcon 必须活着，drop 掉托盘图标就消失了。
pub fn build() -> Result<TrayIcon, String> {
    let limits = Submenu::new(crate::i18n::s().limit, true);
    for n in LIMIT_CHOICES {
        limits
            .append(&MenuItem::with_id(
                format!("{LIMIT_PREFIX}{n}"),
                crate::i18n::s()
                    .menu_limit_item
                    .replace("{}", &n.to_string()),
                true,
                None,
            ))
            .map_err(|e| e.to_string())?;
    }

    let menu = Menu::new();
    menu.append_items(&[
        &MenuItem::with_id(SHOW, crate::i18n::s().menu_show, true, None),
        &MenuItem::with_id(CLEAR, crate::i18n::s().menu_clear, true, None),
        &MenuItem::with_id(THEME, crate::i18n::s().menu_theme, true, None),
        &limits,
        &MenuItem::with_id(QUIT, crate::i18n::s().menu_quit, true, None),
    ])
    .map_err(|e| e.to_string())?;

    let builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        // 左键交给自绘面板（tray/panel.rs），原生菜单只留右键兜底 ——
        // 面板打不开时还能从右键退出。
        .with_menu_on_left_click(false)
        // 左右键都交给自绘面板（tray/panel.rs），原生菜单不再弹。
        // 菜单本身仍挂着：MenuEvent 分派保留，想恢复兜底把这两个开关翻回 true 即可。
        .with_menu_on_right_click(false)
        .with_tooltip("Romi");
    // mac 按菜单栏明暗自动反色。with_icon_templated 是 macOS-only 的方法，
    // Windows 后端没有它（也没有 template 概念），只能走普通 with_icon。
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon());
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(icon());
    builder.build().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    /// 图标必须真的是「有形状 + 有透明底」，全不透明说明 SVG 没解析出路径，
    /// 全透明说明渲染空白 —— 两种在菜单栏上都是一坨黑块或干脆看不见。
    #[test]
    fn test_tray_icon_has_shape_and_alpha() {
        let svg = include_str!("../../icon/clipboard-list.svg").replace("currentColor", "#000000");
        let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap();
        let mut pm = resvg::tiny_skia::Pixmap::new(44, 44).unwrap();
        let s = 44. / tree.size().width();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(s, s),
            &mut pm.as_mut(),
        );
        let a: Vec<u8> = pm.take_demultiplied().chunks(4).map(|p| p[3]).collect();
        let opaque = a.iter().filter(|&&v| v > 200).count();
        let clear = a.iter().filter(|&&v| v < 10).count();
        assert!(opaque > 100, "形状没画出来：只有 {opaque} 个不透明像素");
        assert!(clear > 100, "底色不透明：只有 {clear} 个全透明像素");
    }
}
