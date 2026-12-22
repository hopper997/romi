// release 下按 GUI 子系统链接，双击不再带出终端黑窗。
// debug 保留控制台子系统：排查用的 eprintln 才有地方去。
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app;
mod autostart;
mod clipboard;
mod db;
mod formats;
mod hotkey;
mod i18n;
mod place;
mod store;
mod theme;
mod tray;
mod ui;
mod utils;
mod window;

use clipboard_rs::ClipboardContext;
use gpui_kit::*;
use std::sync::mpsc;
use utils::data_dir;

fn main() {
    // 必须在起任何线程之前取本地时区偏移：time crate 在多线程进程里拒绝查时区。
    // 日志的日期/时刻全靠它，晚一步就只能按 UTC 记。
    utils::init_local_offset();
    let dir = data_dir();
    std::fs::create_dir_all(&dir).expect("建数据目录失败");
    utils::init_logger(utils::log_dir());
    // 单实例：再双击一次 exe / 二进制直接退出，不另起一份。
    // 锁文件的句柄要活到进程结束，下面 move 进常驻循环持有。
    let Some(_instance) = utils::single_instance(&dir) else {
        log::info!("已有实例在跑，本次启动退出");
        return;
    };
    let db_path = dir.join("romi.sqlite");
    log::info!("数据库 {}", db_path.display());
    // 界面语言要在建托盘菜单之前定下来
    i18n::init(&db_path);
    let clip = ClipboardContext::new().expect("拿不到剪贴板");

    let (tx, rx) = mpsc::channel();
    // 这个句柄和 _hotkey / _tray 一起被 move 进下面的常驻循环，见那里的说明
    let _watch = clipboard::watch(tx).expect("起剪贴板监听失败");

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            ui::init(cx);
            // 只挂托盘，不进 Dock。Info.plist 的 LSUIElement 不够 ——
            // gpui 在 did_finish_launching 里会无条件按自己的 activation_policy
            // （默认 Regular）调 setActivationPolicy，把 LSUIElement 覆盖掉。
            // 这正是文档里点名要手动设的场景：会开窗的菜单栏工具。
            cx.set_activation_policy(ActivationPolicy::Accessory);
            // 关窗不退出：这是个常驻托盘程序，弹窗关掉后还要继续收剪贴板
            cx.set_quit_mode(QuitMode::Explicit);

            // 注册失败在 Finder 启动时看不到 stderr，必须落盘。
            // 热键失败最常见的原因是别的 App 独占了同一组合键。
            let _hotkey = hotkey::register().map_err(|e| log::error!("热键注册失败: {e}"));
            let _tray = tray::build().map_err(|e| log::error!("托盘创建失败: {e}"));
            // 图标注册上没有：rect 落在菜单栏内 = NSStatusItem 活着。
            // 刚建好时读到 height=0 / x=0 是正常的 —— status item 还没被菜单栏布局，
            // 要等 run loop 跑起来才有真值，别据此判断图标没显示。
            if let Ok(t) = &_tray {
                log::info!("托盘已建 rect={:?}", t.rect());
            }

            // 三个句柄必须活到程序结束，drop 即注销监听/热键/托盘图标。
            // 不能留在外层闭包里：run() 的 on_finish_launching 是 FnOnce，
            // did_finish_launching 调完就析构，那时 run loop 还没开始跑。
            // 这个循环永不退出，所以挂在这里等价于活到进程结束。
            cx.spawn(async move |cx| {
                let _keep = (_watch, _hotkey, _tray, _instance);
                app::run(cx, rx, clip, db_path).await;
            })
            .detach();
        });
}
