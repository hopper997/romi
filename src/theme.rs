//! 视觉系统。两套主题共用一个锚点色相（暖琥珀 75°），只动明度和彩度。
//!
//! 所有颜色以 OKLCH 定义（注释里），换算成 sRGB 常量给 gpui 用。
//! ui.rs 只引用具名字段，不出现裸色值 —— 改配色只改这个文件。
//!
//! 强调色是**记号笔不是色块**：只用在选中行的 2px 左轨、置顶圆点、⏎ 键帽的边框和文字。
//! 占屏面积远低于 3%。选中行本身用中性抬升面，不用饱和色填充。

use gpui_kit::component::Sizable as _;
use gpui_kit::{Hsla, Rgba, Styled as _};

/// 行高 / 缩略图 / 键帽等尺寸，和颜色一样集中在这里
pub const ROW_H: f32 = 36.;
pub const THUMB: f32 = 24.;
/// 图片行固定高度 = 文字行的 2.5 倍。所有图片占一样大的地方，
/// 列表节奏才稳定，长大图不会一条吃掉半屏。
pub const IMG_ROW_H: f32 = ROW_H * 2.5;
/// 预览宽度。弹窗只有 340 宽，右侧还要留给置顶图标和时间。
/// 定宽定高 + ObjectFit::Contain，图按原比例缩进这个框，不裁不拉伸。
pub const IMG_MAX_W: f32 = 250.;
/// 预览上下留白，预览高 = 行高 - 2 × 它
pub const IMG_PAD: f32 = 8.;
pub const RAIL: f32 = 2.;
pub const HEADER_H: f32 = 44.;
pub const FOOTER_H: f32 = 30.;
pub const TEXT_ROW: f32 = 13.;
pub const TEXT_META: f32 = 11.;
/// 悬停提示的最大宽度。gpui 把 tooltip 夹在窗口内，超宽只会换行不会越窗。
pub const TIP_MAX_W: f32 = 280.;

// ---- 托盘面板 ----
// 面板**两页同高**：切页只动内容，不动窗口尺寸。
// gpui 的窗口只能在创建时定位、resize 是瞬时的，做高度补间要自己起帧循环，
// 而高度一变底部两行就跟着上下起伏。固定高度把这个问题从根上去掉了。
pub const PANEL_W: f32 = 320.;
// 窗口总高 = 头 + 身体 + 底两行。改 PANEL_BODY_H 时这里要跟着加同样的量。
pub const PANEL_H: f32 = 428.;
pub const PANEL_HEAD_H: f32 = 46.;
pub const PANEL_TABS_H: f32 = 30.;
pub const PANEL_BODY_H: f32 = 240.;
pub const PANEL_ROW_H: f32 = 32.;
pub const PANEL_PAD: f32 = 14.;
pub const PANEL_RADIUS: f32 = 14.;
/// 最近列表显示几条
pub const PANEL_ROWS: usize = 5;
/// 切页动画时长与位移幅度
pub const PANEL_ANIM_MS: u64 = 280;
pub const PANEL_SLIDE: f32 = 12.;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Light,
    Dark,
}

#[derive(Clone, Copy)]
pub struct Theme {
    /// 窗口底色
    pub paper: Hsla,
    /// 抬升面：搜索框、键帽底。亮色更亮，暗色更亮（不是更暗）
    pub field: Hsla,
    /// 选中行。亮色下压暗、暗色下抬亮 —— 两个方向都要和纸面拉开可见差
    pub selected: Hsla,
    /// 分隔线、键帽边框
    pub rule: Hsla,
    /// 次要文字：时间、占位符、页脚标签
    pub muted: Hsla,
    /// 主文字
    pub ink: Hsla,
    /// 强调：选中轨、置顶点、主操作键帽
    pub accent: Hsla,
    /// 置顶行底色。暖琥珀淡底，和中性抬升面 selected 拉开色相差；
    /// 悬停时也不让位给 selected，置顶身份要一直在
    pub pinned: Hsla,
}

fn rgb(hex: u32) -> Hsla {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.,
        g: ((hex >> 8) & 0xff) as f32 / 255.,
        b: (hex & 0xff) as f32 / 255.,
        a: 1.,
    }
    .into()
}

/// 亮色：暖白纸面，墨黑文字，焦琥珀强调
/// paper oklch(97.2% .006 75) · ink oklch(21.5% .012 75) · accent oklch(53.5% .155 72)
/// 对比度：正文 16.1:1 · 次要 6.2:1 · 强调 4.9:1
const LIGHT: [u32; 8] = [
    0xF8F5F1, 0xFEFCF9, 0xE6E1DA, 0xDDD8D3, 0x605B55, 0x1D1913, 0xA25900, 0xF5E9D6,
];

/// 暗色：暖炭纸面（不是纯黑），同一色相，只动明度和彩度
/// paper oklch(18.5% .007 75) · ink oklch(94.5% .006 75) · accent oklch(78% .135 78)
/// 对比度：正文 15.8:1 · 次要 6.5:1 · 强调 9.2:1
const DARK: [u32; 8] = [
    0x15120F, 0x1E1B18, 0x2E2A25, 0x383530, 0x9D9790, 0xEFECE8, 0xE6AC45, 0x2A2117,
];

impl Theme {
    /// 透明占位。左轨未选中时用它，保证宽度恒定、选中不位移。
    pub fn surface_transparent(&self) -> Hsla {
        Hsla {
            h: 0.,
            s: 0.,
            l: 0.,
            a: 0.,
        }
    }
}

/// 启动时的外观。优先级：`ROMI_THEME` 环境变量 > 库里存的 > 跟随系统。
/// 环境变量只是临时覆盖，不写回库。弹窗与托盘面板共用同一套判断。
pub fn initial_mode(db: &crate::db::Db, window: &gpui_kit::Window) -> Mode {
    let saved = match db.setting("theme").as_deref() {
        Some("light") => Some(Mode::Light),
        Some("dark") => Some(Mode::Dark),
        _ => None,
    };
    match std::env::var("ROMI_THEME").as_deref() {
        Ok("light") => Mode::Light,
        Ok("dark") => Mode::Dark,
        _ => saved.unwrap_or(match window.appearance() {
            gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark => {
                Mode::Dark
            }
            _ => Mode::Light,
        }),
    }
}

/// gpui-component 的控件（输入框、开关）自带亮暗，要单独设，
/// 否则深色面板配白底控件。
pub fn apply_component(mode: Mode, cx: &mut gpui_kit::App) {
    use gpui_kit::component::{Theme as CTheme, ThemeMode};
    CTheme::global_mut(cx).mode = match mode {
        Mode::Light => ThemeMode::Light,
        Mode::Dark => ThemeMode::Dark,
    };
}

pub fn of(mode: Mode) -> Theme {
    let [paper, field, selected, rule, muted, ink, accent, pinned] = match mode {
        Mode::Light => LIGHT,
        Mode::Dark => DARK,
    };
    Theme {
        paper: rgb(paper),
        field: rgb(field),
        selected: rgb(selected),
        rule: rgb(rule),
        muted: rgb(muted),
        ink: rgb(ink),
        accent: rgb(accent),
        pinned: rgb(pinned),
    }
}

/// 行内小图标。用 Lucide 的路径数据直接内联，不走 asset 加载，
/// 免得图标缺失时静默画成空白。stroke 用 currentColor，颜色由 text_color 给。
pub fn icon(path: &'static str, size: f32, color: gpui_kit::Hsla) -> gpui_kit::component::Icon {
    use gpui_kit::component::Icon;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">{path}</svg>"#
    );
    Icon::default()
        .data(svg.as_bytes())
        .with_size(gpui_kit::px(size))
        .text_color(color)
}

pub const I_SEARCH: &str = r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-3.6-3.6"/>"#;
pub const I_PIN: &str = r#"<path d="M12 17v5"/><path d="M9 10.8V4h6v6.8l2 3.2H7z"/>"#;
pub const I_IMAGE: &str = r#"<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/>"#;
pub const I_FILE: &str = r#"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/>"#;
pub const I_TEXT: &str = r#"<path d="M4 6h16M4 12h12M4 18h8"/>"#;
pub const I_TRASH: &str = r#"<path d="M3 6h18M8 6V4h8v2M6 6l1 14h10l1-14"/>"#;
pub const I_MOON: &str = r#"<path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/>"#;
pub const I_OPEN: &str = r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#;
pub const I_POWER: &str = r#"<path d="M12 3v9"/><path d="M6.6 6.6a8 8 0 1 0 10.8 0"/>"#;
/// 开机自启：向上箭头 + 底座
pub const I_BOOT: &str = r#"<path d="M12 15V3"/><path d="m7 8 5-5 5 5"/><path d="M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4"/>"#;
pub const I_KEYBOARD: &str = r#"<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M8 14h8"/>"#;
