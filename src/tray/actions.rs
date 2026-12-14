//! 托盘菜单项的处理：清空历史 / 切换主题 / 保留条数 / 退出。
//!
//! **这里不能依赖弹窗开着。** 以前这几项都塞在主循环的 `if let Some(o) = &popup`
//! 分支里，窗口关着时点「清空历史」什么都不做，看着就是点了没反应。
//! 策略都在 History 里，主循环把 db 和 history 传进来，直接做，最后再刷界面。
//! 「显示剪贴板历史」不在这里 —— 它要 await 开窗，留在 app.rs 的循环里。

use crate::db::Db;
use crate::store::History;
use crate::window::Open;
use gpui_kit::*;

use super::{CLEAR, LIMIT_PREFIX, QUIT, THEME};

pub fn handle(id: &str, history: &mut History, db: &Db, popup: &Option<Open>, cx: &mut AsyncApp) {
    if id == QUIT {
        log::info!("退出");
        let _ = cx.update(|cx| cx.quit());
        return;
    }
    match id {
        CLEAR => {
            let _ = history.clear(&db);
        }
        THEME => {
            // 主题要刷界面，窗口开着就交给它（它会顺便存设置）；
            // 关着时只翻库里的值，下次开窗生效。
            let opened = popup
                .as_ref()
                .map(|o| cx.update(|cx| o.view.update(cx, |p, cx| p.toggle_theme(cx))));
            if opened.is_none() {
                let next = match db.setting("theme").as_deref() {
                    Some("dark") => "light",
                    _ => "dark",
                };
                let _ = db.set_setting("theme", next);
                log::info!("主题改为 {next}（弹窗关着，下次开窗生效）");
            }
        }
        id if id.starts_with(LIMIT_PREFIX) => {
            if let Ok(n) = id[LIMIT_PREFIX.len()..].parse::<usize>() {
                let _ = history.set_limit(&db, n);
            }
        }
        _ => {}
    }
    // 窗口开着就重读，否则界面停在旧数据上
    if let Some(o) = &popup {
        let _ = cx.update(|cx| o.view.update(cx, |p, cx| p.reload(cx)));
    }
}
