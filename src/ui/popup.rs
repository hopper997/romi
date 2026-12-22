//! 弹窗的状态与交互：搜索、复制、置顶、删除、主题、上限。
//! 渲染在 row.rs / chrome.rs，⌘⌫ 的拦截在 keys.rs。

use crate::clipboard;
use crate::db::Db;
use crate::store::History;
use crate::theme::{self, Mode};
use crate::utils::keep_place;
use clipboard_rs::ClipboardContext;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use std::sync::{Arc, Mutex};

use super::chrome::footer;
use super::keys;
use super::{Copy, Dismiss, Pin, ToggleTheme};

pub struct Popup {
    pub(super) db: Db,
    pub(super) history: History,
    pub(super) search: Entity<InputState>,
    /// 图片行是文字行的 2.5 倍高，两种行高所以用 list，不是 uniform_list
    pub(super) list: ListState,
    pub(super) ids: Vec<i64>,
    /// 当前条目。**由鼠标悬停决定**，没有键盘游标 —— 鼠标指哪条，
    /// ⏎ / ⌘P / ⌘⌫ 就作用在哪条，不会出现「按了没反应」其实是改了另一条。
    pub(super) selected: usize,
    pub(super) clip: ClipboardContext,
    /// 刚从历史写回的是哪条。主循环据此跳过「自己写回」引起的那次捕获，
    /// 否则那条会窜到列表顶部、整个列表重排（见 app.rs 的 from_history）。
    restored: Arc<Mutex<Option<i64>>>,
    /// 缩略图缓存：id → 降采样后的小图。**挂在 Popup 上，窗口一关就释放**。
    /// 失败也记一条 None，否则坏图每帧都重读一次 BLOB。
    pub(super) thumbs: std::collections::HashMap<i64, Option<Arc<RenderImage>>>,
    pub(super) mode: Mode,
    /// ⌘⌫ 的拦截订阅（挡住输入框 + 执行删除，见 new）。interceptor 是 App 级的，
    /// 必须存住句柄，弹窗关掉时 drop 掉，不然每次唤起都留一个常驻拦截。
    _keys: Subscription,
}

impl Popup {
    pub fn new(
        db: Db,
        clip: ClipboardContext,
        restored: Arc<Mutex<Option<i64>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut history = History::load(&db).expect("读历史失败");
        history.limit = History::read_limit(&db);
        let search = cx
            .new(|cx| InputState::new(window, cx).placeholder(crate::i18n::s().search_placeholder));
        search.read(cx).focus_handle(cx).clone().focus(window, cx);

        // 点到弹窗外面就收起来。PopUp 窗口在 App 失去激活时会收到 deactivation，
        // 比自己监听全局鼠标事件省事，也不会误伤弹窗内部的点击。
        cx.observe_window_activation(window, |_, window, _| {
            if !window.is_window_active() {
                window.remove_window();
            }
        })
        .detach();

        cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, event, window, cx| match event {
                InputEvent::Change => this.refilter(cx),
                InputEvent::PressEnter { .. } => this.copy_selected(window, cx),
                _ => {}
            },
        )
        .detach();

        let mode = theme::initial_mode(&db, window);
        theme::apply_component(mode, cx);

        let keys = keys::install(cx);

        let mut this = Self {
            db,
            history,
            search,
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            ids: Vec::new(),
            selected: 0,
            clip,
            restored,
            thumbs: Default::default(),
            mode,
            _keys: keys,
        };
        this.refilter(cx);
        this
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let q = self.search.read(cx).value();
        let ids: Vec<i64> = self.history.search(&q).iter().map(|i| i.id).collect();
        // splice 而不是 reset：reset 会清掉滚动锚点并吞掉一次滚动事件，
        // 而主循环每捕获一条就 reload 一次，用 reset 会让列表不停跳回顶部。
        self.list.splice(0..self.list.item_count(), ids.len());
        log::debug!("过滤命中 {} 条 ids={ids:?}", ids.len());
        self.ids = ids;
        self.selected = 0;
        cx.notify();
    }

    /// 主循环捕获入库后叫这里重读。窗口关着时也在入库，所以捕获不在这里做。
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.history.reload(&self.db).is_ok() {
            self.refilter(cx);
        }
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.mode = match self.mode {
            Mode::Light => Mode::Dark,
            Mode::Dark => Mode::Light,
        };
        theme::apply_component(self.mode, cx);
        let name = match self.mode {
            Mode::Light => "light",
            Mode::Dark => "dark",
        };
        let _ = self.db.set_setting("theme", name);
        log::info!("主题改为 {name}");
        cx.notify();
    }

    fn selected_id(&self) -> Option<i64> {
        self.ids.get(self.selected).copied()
    }

    pub(super) fn copy_selected(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        let Some(id) = self.selected_id() else { return };
        let Ok(contents) = self.db.contents(id) else {
            return;
        };
        let ok = clipboard::restore(&self.clip, &contents);
        // 只记格式名与字节数，正文一个字都不进日志
        log::info!(
            "复制 id={id} 下标={} 表示={:?} 结果={ok:?}",
            self.selected,
            contents
                .iter()
                .map(|(f, b)| (f.as_str(), b.len()))
                .collect::<Vec<_>>()
        );
        if ok.is_ok() {
            // 告诉主循环：下一次剪贴板变化是我自己写回的，别当成新复制
            *self.restored.lock().unwrap() = Some(id);
            // 内容已读进内存并写回，这里只改 items 的时间列，不影响这次复制
            let _ = self.history.promote(&self.db, id, crate::utils::now_secs());
            window.remove_window();
        }
    }

    fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_id() {
            let ix = self.selected;
            let _ = self.history.toggle_pin(&self.db, id);
            self.refilter(cx);
            self.selected = keep_place(ix, self.ids.len());
        }
    }

    pub(super) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_id() {
            let ix = self.selected;
            let _ = self.history.remove(&self.db, id);
            self.refilter(cx);
            self.selected = keep_place(ix, self.ids.len());
        }
    }
}

impl Render for Popup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::of(self.mode);
        let ids = self.ids.clone();
        let entity = cx.entity();

        div()
            .key_context("Romi")
            .size_full()
            .flex()
            .flex_col()
            .bg(t.paper)
            .text_color(t.ink)
            .text_size(px(theme::TEXT_ROW))
            .on_action(cx.listener(|this, _: &Copy, window, cx| this.copy_selected(window, cx)))
            .on_action(cx.listener(|this, _: &Pin, _, cx| this.toggle_pin(cx)))
            .on_action(cx.listener(|this, _: &ToggleTheme, _, cx| this.toggle_theme(cx)))
            .on_action(cx.listener(|_, _: &Dismiss, window, _| window.remove_window()))
            .child(self.header(t))
            .child(if ids.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(t.muted)
                    .child(crate::i18n::s().empty)
                    .into_any_element()
            } else {
                list(self.list.clone(), move |ix, window, cx| {
                    entity.update(cx, |this, cx| this.render_row(t, ids[ix], ix, window, cx))
                })
                .flex_1()
                .into_any_element()
            })
            .child(footer(t))
    }
}
