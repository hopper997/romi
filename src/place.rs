//! 弹窗唤起位置。纯几何 `place()` 不碰平台，可 cargo test；
//! 平台差异只有 `mouse()` / `screens()` 两个取数函数。
//!
//! gpui 的窗口**只能在创建时定位**（PlatformWindow 没有 move/set_position），
//! 所以每次唤起都是销毁旧窗口 + 按这里算出的 bounds 开新窗口。

#[cfg(any(test, not(target_os = "linux")))]
use gpui_kit::size;
use gpui_kit::{Bounds, Pixels, Point, Size, point, px};

/// 窗口与鼠标之间的间隙
const GAP: f32 = 8.;

/// 算窗口该落在哪。`screens` 传各屏的**可见**区域（已排除 Dock / 任务栏）。
///
/// 规则：选鼠标所在屏 → 落鼠标右下 → 右边放不下就翻到左侧、下面放不下就翻到上方 →
/// 仍放不下才夹进屏内。翻转优先于硬夹，否则鼠标在角落时窗口会盖住鼠标。
pub fn place(
    mouse: Point<Pixels>,
    win: Size<Pixels>,
    screens: &[Bounds<Pixels>],
) -> Bounds<Pixels> {
    if screens.is_empty() {
        return Bounds::new(mouse, win);
    }
    // 鼠标不在任何屏内（屏间缝隙、坐标异常）时退而取中心最近的一块
    let s = screens
        .iter()
        .find(|s| s.contains(&mouse))
        .unwrap_or_else(|| {
            screens
                .iter()
                .min_by_key(|s| {
                    let c = s.center();
                    let (dx, dy) = (f32::from(c.x - mouse.x), f32::from(c.y - mouse.y));
                    (dx * dx + dy * dy) as i64
                })
                .expect("screens 非空")
        });

    let (mut x, mut y) = (mouse.x + px(GAP), mouse.y + px(GAP));
    if x + win.width > s.right() {
        x = mouse.x - px(GAP) - win.width;
    }
    if y + win.height > s.bottom() {
        y = mouse.y - px(GAP) - win.height;
    }
    // 屏幕比窗口还小，翻转也救不了，最后夹进可见区域
    // 上界要先和左上角取大，否则窗口比屏幕大时 max/min 会互相打架、夹出负坐标
    let x = x.clamp(s.left(), (s.right() - win.width).max(s.left()));
    let y = y.clamp(s.top(), (s.bottom() - win.height).max(s.top()));
    Bounds::new(point(x, y), win)
}

/// 全局鼠标坐标：左上原点、**逻辑像素**、跨屏全局坐标系。
///
/// Windows 的 GetCursorPos 给的是物理像素，按鼠标所在屏的 scale factor 换算 ——
/// 逐屏换算而不是统一除一个值，混合 DPI（主屏 150% + 副屏 100%）才不会偏。
pub fn mouse() -> Option<Point<Pixels>> {
    #[cfg(target_os = "macos")]
    {
        use core_graphics::event::CGEvent;
        use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
        // Quartz 全局坐标本来就是左上原点、逻辑点，和 gpui 一致，不用翻转。
        // （NSEvent::mouseLocation 是左下原点，用它反而要翻，容易错。）
        let src = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
        let loc = CGEvent::new(src).ok()?.location();
        Some(point(px(loc.x as f32), px(loc.y as f32)))
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        let (raw_x, raw_y) = (p.x as f32, p.y as f32);
        let scale = physical_screens()
            .iter()
            .find(|(b, _)| {
                raw_x >= f32::from(b.left())
                    && raw_x < f32::from(b.right())
                    && raw_y >= f32::from(b.top())
                    && raw_y < f32::from(b.bottom())
            })
            .map(|(_, s)| *s)
            .unwrap_or(1.0);
        Some(point(px(raw_x / scale), px(raw_y / scale)))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// Windows：各屏的**物理**像素区域 + scale factor，只给 mouse() 换算用。
///
/// ponytail: gpui 的 PlatformDisplay 不暴露 scale_factor，所以这里自己读系统显示器列表。
/// Windows 侧未实机验证；如果落点偏了，先怀疑这里的 DPI 换算。
#[cfg(target_os = "windows")]
fn physical_screens() -> Vec<(Bounds<Pixels>, f32)> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::core::BOOL; // 0.61 起 BOOL 在 core 不在 Foundation
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(data.0 as *mut Vec<(Bounds<Pixels>, f32)>);
            let mut info: windows::Win32::Graphics::Gdi::MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32;
            if windows::Win32::Graphics::Gdi::GetMonitorInfoW(h, &mut info).as_bool() {
                let r = info.rcMonitor;
                let (mut dx, mut dy) = (96u32, 96u32);
                let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                let scale = dx as f32 / 96.0;
                out.push((
                    Bounds::new(
                        point(px(r.left as f32), px(r.top as f32)),
                        size(px((r.right - r.left) as f32), px((r.bottom - r.top) as f32)),
                    ),
                    scale,
                ));
            }
        }
        BOOL(1) // 非零 = 继续枚举下一块屏
    }

    let mut out = Vec::new();
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut out as *mut _ as isize),
        )
    };
    out
}

/// 托盘面板落点：水平居中对齐图标中心、顶边贴图标下沿，再夹进图标所在屏。
/// 纯几何，可单测；物理像素换算在外面做。
pub fn panel_at(
    icon: Bounds<Pixels>,
    win: Size<Pixels>,
    screens: &[Bounds<Pixels>],
) -> Bounds<Pixels> {
    let (mut x, mut y) = (
        f32::from(icon.center().x - win.width / 2.),
        f32::from(icon.bottom()) + 4.,
    );
    let center = point(icon.left() + icon.size.width / 2., icon.top());
    if let Some(s) = screens
        .iter()
        .find(|s| s.contains(&center))
        .or_else(|| screens.first())
    {
        // 上界先和左上角取大，屏比面板还小时不至于夹出负坐标
        let max_x = (s.right() - win.width - px(4.)).max(s.left() + px(4.));
        let max_y = (s.bottom() - win.height - px(4.)).max(s.top() + px(4.));
        x = x.clamp(f32::from(s.left()) + 4., f32::from(max_x));
        y = y.clamp(f32::from(s.top()) + 4., f32::from(max_y));
    }
    Bounds::new(point(px(x), px(y)), win)
}

/// 托盘图标的 rect 是**物理像素**，gpui 的窗口 bounds 要逻辑点，得除以那块屏的 scale。
/// 传进来的点是物理的，所以逐屏试：physical / 该屏 scale 落在该屏内，就是它。
/// 拿不到就退回 1.0 —— 落点偏一点也比分不出屏强。
pub fn scale_for_physical(x: f32, y: f32) -> f32 {
    #[cfg(target_os = "macos")]
    {
        use core_graphics::display::{CGDirectDisplayID, CGDisplay, CGGetActiveDisplayList};
        let mut ids = [0u32; 16];
        let mut n = 0;
        if unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) } != 0 {
            return 1.;
        }
        for &id in &ids[..n as usize] {
            let d = CGDisplay::new(id as CGDirectDisplayID);
            let b = d.bounds();
            // 逻辑宽 vs 物理宽 = 该屏的 backing scale
            let scale = d
                .display_mode()
                .map(|m| m.pixel_width() as f32 / m.width() as f32)
                .filter(|s| *s > 0.)
                .unwrap_or(1.);
            let (lx, ly) = (x / scale, y / scale);
            if lx >= b.origin.x as f32
                && lx < (b.origin.x + b.size.width) as f32
                && ly >= b.origin.y as f32
                && ly < (b.origin.y + b.size.height) as f32
            {
                return scale;
            }
        }
        1.
    }
    #[cfg(target_os = "windows")]
    {
        for (b, scale) in physical_screens() {
            let (lx, ly) = (x / scale, y / scale);
            if lx >= f32::from(b.left())
                && lx < f32::from(b.right())
                && ly >= f32::from(b.top())
                && ly < f32::from(b.bottom())
            {
                return scale;
            }
        }
        1.
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (x, y);
        1.
    }
}

/// 各屏可见区域（排除 Dock / 任务栏），全局坐标，交给 place()。
///
/// mac 上**不能用 gpui 的 `PlatformDisplay::bounds()` / `visible_bounds()`**：
/// 前者 origin 恒为 0，后者是屏内相对坐标，两块屏会叠成一团（gpui-pre-macos/display.rs:114）。
/// 所以这里用 CGDisplayBounds 拿真实全局坐标，再按 gpui 的 DisplayId 找对应屏，
/// 只从它那里取菜单栏 / Dock 的内缩量。
pub fn screens(cx: &gpui_kit::App) -> Vec<Bounds<Pixels>> {
    #[cfg(target_os = "macos")]
    {
        use core_graphics::display::{CGDirectDisplayID, CGDisplay, CGGetActiveDisplayList};
        let mut ids = [0u32; 16];
        let mut n = 0u32;
        if unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) } != 0 {
            return Vec::new();
        }
        let displays = cx.displays();
        return ids[..n as usize]
            .iter()
            .map(|&id| {
                let g = CGDisplay::new(id as CGDirectDisplayID).bounds();
                let full = Bounds::new(
                    point(px(g.origin.x as f32), px(g.origin.y as f32)),
                    size(px(g.size.width as f32), px(g.size.height as f32)),
                );
                // gpui 的 visible_bounds 是屏内相对的，只拿它的四边内缩
                let inset = displays
                    .iter()
                    .find(|d| u64::from(d.id()) == id as u64)
                    .map(|d| d.visible_bounds());
                match inset {
                    Some(v) => Bounds::new(
                        point(full.origin.x + v.origin.x, full.origin.y + v.origin.y),
                        v.size,
                    ),
                    None => full,
                }
            })
            .collect();
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Windows 的 gpui 实现给的是全局坐标，可直接用。未实机验证。
        cx.displays().iter().map(|d| d.visible_bounds()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }
    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }
    const WIN: (f32, f32) = (420., 480.);
    fn win() -> Size<Pixels> {
        size(px(WIN.0), px(WIN.1))
    }

    #[test]
    fn test_place_corners_and_multi_display() {
        let main = screen(0., 0., 1920., 1080.);
        let one = [main];

        // 左上：右下方，留 8px
        let b = place(at(100., 100.), win(), &one);
        assert_eq!((f32::from(b.left()), f32::from(b.top())), (108., 108.));

        // 右上角：翻到鼠标左侧，仍在下方
        let b = place(at(1900., 100.), win(), &one);
        assert_eq!(f32::from(b.left()), 1900. - 8. - WIN.0);
        assert_eq!(f32::from(b.top()), 108.);

        // 左下角：翻到鼠标上方，仍在右侧
        let b = place(at(100., 1070.), win(), &one);
        assert_eq!(f32::from(b.left()), 108.);
        assert_eq!(f32::from(b.top()), 1070. - 8. - WIN.1);

        // 右下角：两个方向都翻，窗口完整在屏内且不盖住鼠标
        let b = place(at(1919., 1079.), win(), &one);
        assert_eq!(f32::from(b.right()), 1919. - 8.);
        assert_eq!(f32::from(b.bottom()), 1079. - 8.);
        assert!(b.right() <= main.right() && b.bottom() <= main.bottom());

        // 副屏在右侧：鼠标过去，窗口也必须过去
        let right = screen(1920., 0., 2560., 1440.);
        let two = [main, right];
        let b = place(at(2500., 400.), win(), &two);
        assert!(b.left() >= right.left(), "窗口没跟到副屏");

        // 副屏在左侧（负坐标）：不能因为负数就跑回主屏
        let left = screen(-1920., 0., 1920., 1080.);
        let two = [main, left];
        let b = place(at(-100., 500.), win(), &two);
        assert!(b.right() <= left.right() && b.left() >= left.left());
        // 贴着副屏右边缘 → 向左翻，不能越界回主屏
        let b = place(at(-1., 500.), win(), &two);
        assert!(b.right() <= px(-1. - 8.));

        // 副屏在上方（负 y）
        let above = screen(0., -1440., 2560., 1440.);
        let b = place(at(1000., -1400.), win(), &[main, above]);
        assert!(b.top() >= above.top());

        // 鼠标落在两屏缝隙里：取中心最近的一块，不 panic
        let gap = [
            screen(0., 0., 1000., 1000.),
            screen(2000., 0., 1000., 1000.),
        ];
        let b = place(at(1500., 500.), win(), &gap);
        assert!(b.left() >= px(0.));

        // 屏幕比窗口还小：夹进屏内，不出现负宽度落点
        let tiny = [screen(0., 0., 200., 200.)];
        let b = place(at(150., 150.), win(), &tiny);
        assert_eq!((f32::from(b.left()), f32::from(b.top())), (0., 0.));

        // 没有屏幕信息也不 panic
        let b = place(at(10., 20.), win(), &[]);
        assert_eq!(f32::from(b.left()), 10.);
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    fn screen(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }
    const W: f32 = 320.;
    const H: f32 = 412.;
    fn win() -> Size<Pixels> {
        size(px(W), px(H))
    }
    fn icon(x: f32, y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(24.), px(22.)))
    }

    #[test]
    fn test_panel_at_centers_and_clamps() {
        let main = screen(0., 0., 1920., 1080.);
        // 常规：面板中心对齐图标中心，顶边在菜单栏下沿再留 4
        let b = panel_at(icon(1700., 0.), win(), &[main]);
        assert_eq!(f32::from(b.left()) + W / 2., 1712.);
        assert_eq!(f32::from(b.top()), 26.);

        // 图标贴左边缘：面板不能跑到屏外
        let b = panel_at(icon(0., 0.), win(), &[main]);
        assert!(b.left() >= px(4.), "面板越出左边界");

        // 副屏在左侧（负坐标）：面板跟着过去，不回主屏
        let left = screen(-1920., 0., 1920., 1080.);
        let b = panel_at(icon(-100., 0.), win(), &[main, left]);
        assert!(b.right() <= left.right() && b.left() >= left.left());

        // 屏比面板还小：夹进屏内，不出现负宽高落点
        let tiny = screen(0., 0., 200., 300.);
        let b = panel_at(icon(150., 0.), win(), &[tiny]);
        assert_eq!((f32::from(b.left()), f32::from(b.top())), (4., 4.));

        // 没有屏幕信息也不 panic
        let b = panel_at(icon(100., 0.), win(), &[]);
        assert_eq!(f32::from(b.left()) + W / 2., 112.);
    }
}
