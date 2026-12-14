//! 唤起 = 重建。gpui 的 `PlatformWindow` 只有 resize，没有 move/set_position，
//! 所以每次唤起都是 remove_window() + 按新 bounds open_window()，代价是滚动位置重置。

use crate::db::Db;
use crate::place;
use crate::tray::{Cmd, Panel};
use crate::ui::Popup;
use clipboard_rs::ClipboardContext;
use gpui_kit::*;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// 弹窗尺寸。place() 按它算落点。
const WIN_W: f32 = 340.;
const WIN_H: f32 = 600.;

/// 已打开的弹窗：窗口句柄用来关掉它，实体用来刷新它。
pub struct Open {
    pub window: AnyWindowHandle,
    pub view: Entity<Popup>,
}

/// 关旧窗口、在鼠标位置开新窗口。
///
/// 每次都重开一个 Db 连接：窗口要拿走 Db，而主循环自己也要一个用于捕获。
/// ponytail: WAL 下多连接读写没问题，一次 open 是毫秒级，比把 Connection 包成
/// Arc<Mutex<>> 再改 14 个方法省事得多。真成瓶颈再共享。
pub async fn show(
    cx: &mut AsyncApp,
    old: Option<Open>,
    db_path: &Path,
    restored: Arc<Mutex<Option<i64>>>,
) -> Option<Open> {
    let bounds = cx.update(|cx| {
        if let Some(o) = old {
            let _ = o.window.update(cx, |_, window, _| window.remove_window());
        }
        let win = size(px(WIN_W), px(WIN_H));
        let at = place::mouse().map(|m| place::place(m, win, &place::screens(cx)));
        // 拿不到鼠标坐标就退回主屏中央，不能因为定位失败就不弹窗
        at.unwrap_or_else(|| {
            log::warn!("拿不到鼠标坐标或屏幕信息，弹窗退回主屏中央");
            let area = cx
                .primary_display()
                .map(|d| d.visible_bounds())
                .unwrap_or(Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(1440.), px(900.)),
                ));
            Bounds::centered_at(area.center(), win)
        })
    });

    let path = db_path.to_path_buf();
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        is_resizable: false,
        kind: WindowKind::PopUp,
        ..Default::default()
    };
    let task = cx.update(|cx| {
        gpui_kit::open_window(options, cx, move |window, cx| {
            let db = Db::open(&path).expect("打开数据库失败");
            let clip = ClipboardContext::new().expect("拿不到剪贴板");
            cx.new(|cx| Popup::new(db, clip, restored, window, cx))
        })
    });
    let (window, view) = task.await.ok()?;
    log::debug!("弹窗已开 bounds={bounds:?}");
    cx.update(|cx| {
        cx.activate(true);
        // Windows 的 App 级 activate 是空实现，必须再激活窗口本身：
        // 不抢前台就永远收不到 WM_ACTIVATE 失活，点外面收不起弹窗。
        // mac 上等价于把窗口设为 key，无副作用。
        let _ = window.update(cx, |_, window, _| window.activate_window());
    });
    Some(Open { window, view })
}

/// 已打开的托盘面板。和弹窗分开存：两个窗口可以同时开着，互不顶替。
pub struct PanelOpen {
    pub window: AnyWindowHandle,
    pub view: Entity<Panel>,
}

/// 在托盘图标正下方开面板。`rect` 是 tray-icon 给的**物理像素**矩形。
///
/// 水平居中对齐图标中心、顶边贴菜单栏下沿 —— 和 CC Switch 那类托盘面板一致。
/// 面板尺寸固定，切页不改窗口大小（见 tray/panel.rs）。
pub async fn show_panel(
    cx: &mut AsyncApp,
    old: Option<PanelOpen>,
    db_path: &Path,
    cmd: Sender<Cmd>,
    rect: tray_icon::Rect,
    restored: Arc<Mutex<Option<i64>>>,
) -> Option<PanelOpen> {
    let scale = crate::place::scale_for_physical(rect.position.x as f32, rect.position.y as f32);
    let icon_x = rect.position.x as f32 / scale;
    let icon_y = rect.position.y as f32 / scale;
    let icon_w = rect.size.width as f32 / scale;
    let icon_h = rect.size.height as f32 / scale;

    let bounds = cx.update(|cx| {
        if let Some(o) = old {
            let _ = o.window.update(cx, |_, window, _| window.remove_window());
        }
        let win = size(px(crate::theme::PANEL_W), px(crate::theme::PANEL_H));
        let icon = Bounds::new(point(px(icon_x), px(icon_y)), size(px(icon_w), px(icon_h)));
        crate::place::panel_at(icon, win, &crate::place::screens(cx))
    });

    let path = db_path.to_path_buf();
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        is_resizable: false,
        kind: WindowKind::PopUp,
        // 透明底 + 内容层圆角，才有截图那种圆角卡片；gpui 的 mac 实现特意保住了窗口投影
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let task = cx.update(|cx| {
        gpui_kit::open_window(options, cx, move |window, cx| {
            let db = Db::open(&path).expect("打开数据库失败");
            let clip = ClipboardContext::new().expect("拿不到剪贴板");
            cx.new(|cx| Panel::new(db, clip, cmd, restored, window, cx))
        })
    });
    let (window, view) = task.await.ok()?;
    log::debug!("面板已开 bounds={bounds:?}");
    cx.update(|cx| {
        cx.activate(true);
        let _ = window.update(cx, |_, window, _| window.activate_window());
    });
    Some(PanelOpen { window, view })
}
