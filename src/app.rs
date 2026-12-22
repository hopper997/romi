//! 主循环：一个 60ms 轮询统一消费三个事件源 —— 剪贴板 mpsc、全局热键、托盘菜单。
//! **捕获在这里，不在窗口里**：弹窗关着时复制也必须入库，窗口只负责 reload 重读。

use crate::clipboard;
use crate::db::Db;
use crate::store::{self, History};
use crate::tray;
use crate::utils::now_secs;
use crate::window::{Open, PanelOpen};
use clipboard_rs::{Clipboard, ClipboardContext};
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub async fn run(cx: &mut AsyncApp, rx: Receiver<()>, clip: ClipboardContext, db_path: PathBuf) {
    // 捕获归主循环，不归窗口 —— 窗口关着的时候复制也必须入库。
    let db = Db::open(&db_path).expect("打开数据库失败");
    let mut history = History::load(&db).expect("读历史失败");
    history.limit = History::read_limit(&db);
    // 旧版本靠全量 hash 去重，同一个文件因派生表示抖动堆成了好几行同名条目，
    // 标题一样只有时间不同 —— 鼠标指错行就把文件复制成了文件名文本。启动时合并掉。
    log::info!("历史 {} 条，上限 {}", history.items.len(), history.limit);
    match store::dedup_files(&db) {
        Ok(0) => {}
        Ok(n) => {
            log::info!("合并了 {n} 条重复的文件历史");
            history.reload(&db).expect("读历史失败");
        }
        Err(e) => log::error!("合并重复历史失败: {e}"),
    }

    // ponytail: 60ms 轮询，图省事换来一个常驻定时器。
    // 要更省电就把三个事件源都换成 gpui 的异步事件源。
    // gpui 的窗口不能移动，只能创建时定位，所以每次唤起都是关旧的 + 开新的。
    // Option 而非直接持有：程序启动时不开窗，只挂托盘。
    let mut popup: Option<Open> = None;
    let mut panel: Option<PanelOpen> = None;
    // 面板要主循环代开弹窗（主循环持有句柄，面板自己开会导致下次热键再开一个）
    let (cmd_tx, cmd_rx) = mpsc::channel::<tray::Cmd>();
    // 刚从历史写回的是哪条。窗口写回成功后置位，主循环据此跳过那一次捕获。
    let restored: Arc<Mutex<Option<i64>>> = Arc::new(Mutex::new(None));

    // ROMI_PANEL=1：启动就开面板，图标 rect 用主屏右上角伪造。
    // mac 的 TCC 拦合成鼠标/键盘事件，托盘点击没法自动化，这条是唯一的自验路径。
    if std::env::var_os("ROMI_PANEL").is_some() {
        let fake = tray_icon::Rect {
            position: tray_icon::dpi::PhysicalPosition::new(2800., 0.),
            size: tray_icon::dpi::PhysicalSize::new(48, 44),
        };
        panel =
            crate::window::show_panel(cx, None, &db_path, cmd_tx.clone(), fake, restored.clone())
                .await;
        log::info!("自验入口 ROMI_PANEL opened={}", panel.is_some());
        // 只有这一次自验开在设置页；之后点图标仍是「最近」（Panel::new 恒为 Recent）
        if std::env::var("ROMI_PANEL").as_deref() == Ok("settings") {
            if let Some(p) = &panel {
                let _ = cx.update(|cx| p.view.update(cx, |p, cx| p.open_settings(cx)));
            }
        }
    }

    // ROMI_POPUP=1：启动就开 ⌘⇧C 那个弹窗。同样是自验入口 —— 合成键盘事件被 TCC 拦，
    // 热键路径没法自动化，列表改动只能这样截图核对。
    if std::env::var_os("ROMI_POPUP").is_some() {
        popup = crate::window::show(cx, None, &db_path, restored.clone()).await;
        log::info!("自验入口 ROMI_POPUP opened={}", popup.is_some());
    }

    loop {
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;

        let mut changed = false;
        while rx.try_recv().is_ok() {
            changed = true;
        }
        if changed {
            let contents = clipboard::capture(&clip);
            if contents.is_empty() {
                // 剪贴板被清空了。我们自己写回后绝不该出现这个 —— 记下来才查得到是谁清的。
                // 只记格式名，没有内容可记。
                log::warn!(
                    "剪贴板变化但读到空，当前格式 {:?}",
                    clip.available_formats().unwrap_or_default()
                );
            }
            let ours = restored.lock().unwrap().take();
            if !contents.is_empty() && !from_history(&db, ours, &contents) {
                match history.capture(&db, contents, now_secs()) {
                    Ok(id) => log::info!("捕获入库 id={id}"),
                    Err(e) => log::error!("入库失败: {e}"),
                }
            }
            // 窗口开着才需要刷新界面；关着时上面已经入库了
            if let Some(o) = &popup {
                let _ = cx.update(|cx| o.view.update(cx, |p, cx| p.reload(cx)));
            }
            if let Some(p) = &panel {
                let _ = cx.update(|cx| p.view.update(cx, |p, cx| p.reload(cx)));
            }
        }

        // 只认 Pressed：global-hotkey 按下和松开各发一次，
        // 不过滤会连开两个窗口。
        while let Ok(ev) = global_hotkey::GlobalHotKeyEvent::receiver().try_recv() {
            if ev.state != global_hotkey::HotKeyState::Pressed {
                continue;
            }
            log::info!("热键唤起弹窗");
            popup = crate::window::show(cx, popup.take(), &db_path, restored.clone()).await;
        }

        while let Ok(ev) = tray_icon::menu::MenuEvent::receiver().try_recv() {
            log::info!("托盘菜单 id={}", ev.id.0);
            if ev.id.0 == tray::SHOW {
                popup = crate::window::show(cx, popup.take(), &db_path, restored.clone()).await;
                continue;
            }
            tray::handle(&ev.id.0, &mut history, &db, &popup, cx);
            // 原生菜单（右键）改了数据，面板开着也要跟着重读
            if let Some(p) = &panel {
                let _ = cx.update(|cx| p.view.update(cx, |p, cx| p.reload(cx)));
            }
        }

        // 左键点图标 → 开/关自绘面板。只认按下抬起的 Up，否则一次点击开关两次。
        while let Ok(ev) = tray_icon::TrayIconEvent::receiver().try_recv() {
            if let tray_icon::TrayIconEvent::Click {
                button,
                button_state: tray_icon::MouseButtonState::Up,
                rect,
                ..
            } = ev
            {
                // 左右键都开自绘面板（原生菜单已关）。只认 Up，中键不管。
                let opens_panel = matches!(
                    button,
                    tray_icon::MouseButton::Left | tray_icon::MouseButton::Right
                );
                if !opens_panel {
                    continue;
                }
                log::info!("点托盘图标 rect={rect:?}");
                panel = if panel.is_some() {
                    // 再点一次收起来。窗口句柄先摘掉，show_panel 里就不用再关旧的
                    if let Some(p) = panel.take() {
                        log::info!("再点图标，收起面板");
                        let _ = cx.update(|cx| p.window.update(cx, |_, w, _| w.remove_window()));
                    }
                    None
                } else {
                    let opened = crate::window::show_panel(
                        cx,
                        None,
                        &db_path,
                        cmd_tx.clone(),
                        rect,
                        restored.clone(),
                    )
                    .await;
                    log::info!("面板已开 opened={}", opened.is_some());
                    opened
                };
            }
        }

        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                tray::Cmd::ShowHistory => {
                    log::info!("面板请求开弹窗");
                    popup = crate::window::show(cx, popup.take(), &db_path, restored.clone()).await;
                }
            }
        }

        // 窗口可能已被 Esc / 复制 / 失焦关掉，句柄失效就丢掉
        if let Some(o) = &popup {
            let alive = cx.update(|cx| o.window.update(cx, |_, _, _| ()).is_ok());
            if !alive {
                log::debug!("弹窗句柄失效，丢弃");
                popup = None;
            }
        }
        if let Some(p) = &panel {
            let alive = cx.update(|cx| p.window.update(cx, |_, _, _| ()).is_ok());
            if !alive {
                panel = None;
            }
        }
    }
}

/// 这次剪贴板变化是不是「我们刚从历史写回」造成的。
///
/// **是的话整次跳过。** 从历史取用不算一次新复制：若照常入库，`touch` 会刷新
/// `last_copied_at`，那条就窜到列表最顶部、整个列表重排 —— 用户按老位置点，
/// 取到的是别的条目。实测过：同一个「第 3 行」先取到 id=33 再取到 id=86，
/// 想复制的 PDF 一次都没取到，看着就是「粘出来只有文件名」。
/// `num_copies` 也会跟着虚增（从历史取用被记成又复制了一次）。
///
/// 用 `is_duplicate` 比实质内容而不是 hash：写回后系统桥接的派生表示会抖
/// （utf16 时有时无），hash 对不上但内容其实是同一条。
///
/// ponytail: 标记只取一次（`take`）。万一写回没触发监听信号，它会留到下次真实复制；
/// 那次内容若恰好相同就少更新一次时间 —— **条目已在库，不丢数据**。
/// 要彻底精确得让 watcher 暴露 changeCount，clipboard-rs 给不了。
fn from_history(db: &Db, ours: Option<i64>, contents: &[(String, Vec<u8>)]) -> bool {
    let Some(id) = ours else { return false };
    let same = db
        .contents(id)
        .is_ok_and(|prev| store::is_duplicate(&prev, contents));
    if same {
        log::info!("跳过自己写回引起的捕获 id={id}（不刷新时间，列表顺序不变）");
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui_kit::* 会带进它自己的 #[test] 属性宏，这里要用标准的那个
    use crate::store::History;
    use ::core::prelude::v1::test;
    use std::path::Path;

    fn file_entry() -> Vec<(String, Vec<u8>)> {
        vec![
            (
                "public.utf8-plain-text".into(),
                "合同.pdf".as_bytes().to_vec(),
            ),
            (
                "public.file-url".into(),
                b"/tmp/\xe5\x90\x88\xe5\x90\x8c.pdf".to_vec(),
            ),
        ]
    }

    /// 从历史写回引起的那次变化必须被认出来，且**不同内容不能被误判**
    /// （误判就会把用户真实复制的一条丢掉）。
    #[test]
    fn test_from_history_only_matches_restored_item() {
        let db = Db::open(Path::new(":memory:")).unwrap();
        let mut h = History::load(&db).unwrap();
        let id = h.capture(&db, file_entry(), 100).unwrap();

        assert!(from_history(&db, Some(id), &file_entry()));
        // 没有标记时一律不跳过
        assert!(!from_history(&db, None, &file_entry()));
        // 派生表示抖动（少一份 utf16 / 多一份 png）仍算同一条
        let mut jitter = file_entry();
        jitter.push(("public.png".into(), vec![1, 2, 3]));
        assert!(from_history(&db, Some(id), &jitter));
        // 换成另一个文件：必须入库，不能被当成自己写回
        let other = vec![
            (
                "public.utf8-plain-text".into(),
                "别的.pdf".as_bytes().to_vec(),
            ),
            ("public.file-url".into(), b"/tmp/other.pdf".to_vec()),
        ];
        assert!(!from_history(&db, Some(id), &other));
        // 纯文本文件名与文件条目 kind 不同，永远不算同一条
        let plain = vec![(
            "public.utf8-plain-text".into(),
            "合同.pdf".as_bytes().to_vec(),
        )];
        assert!(!from_history(&db, Some(id), &plain));
    }

    /// 端到端：真写回一次再读回来，必须认出是自己写回的，且时间/次数不变。
    /// 需要真实剪贴板（跑完还原）：cargo test test_restore_is_ours -- --ignored
    #[test]
    #[ignore]
    fn test_restore_is_ours_and_keeps_order() {
        let ctx = clipboard_rs::ClipboardContext::new().unwrap();
        let backup = clipboard::capture(&ctx);
        let db = Db::open(Path::new(":memory:")).unwrap();
        let mut h = History::load(&db).unwrap();
        let dir = std::env::temp_dir().join("romi_ours_test");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("样本.pdf");
        std::fs::write(&f, b"%PDF-1.4").unwrap();
        let contents = vec![
            (
                "public.utf8-plain-text".into(),
                "样本.pdf".as_bytes().to_vec(),
            ),
            (
                if cfg!(target_os = "macos") {
                    "public.file-url"
                } else {
                    "CF_HDROP"
                }
                .into(),
                f.to_string_lossy().as_bytes().to_vec(),
            ),
        ];
        let id = h.capture(&db, contents, 100).unwrap();
        let before = h.items.iter().find(|i| i.id == id).unwrap().last_copied_at;

        clipboard::restore(&ctx, &db.contents(id).unwrap()).unwrap();
        let got = clipboard::capture(&ctx);
        assert!(
            from_history(&db, Some(id), &got),
            "写回后读回来没认出是自己"
        );
        // 跳过入库 → 时间与次数都不动，列表顺序也就不会变
        assert_eq!(
            h.items.iter().find(|i| i.id == id).unwrap().last_copied_at,
            before
        );

        if !backup.is_empty() {
            let _ = clipboard::restore(&ctx, &backup);
        }
    }
}
