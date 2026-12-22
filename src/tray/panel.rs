//! 托盘面板：点菜单栏图标弹出的自绘小窗口。
//!
//! 原生 `NSMenu` 只能画文字和勾选，圆角卡片 / 分段控件 / 开关都做不出来，
//! 所以左键改成开这个 gpui 窗口，右键仍走原生菜单兜底（见 build.rs）。
//!
//! **两页固定同高**：切页只动内容，不改窗口尺寸 —— gpui 的 resize 是瞬时的，
//! 做高度补间要自己起帧循环，而高度一变底部两行就跟着上下起伏。
//! 内容区叠两页，切页时新页淡入 + 侧向滑入，分段滑块同步滑动。

use crate::autostart;
use crate::clipboard;
use crate::db::Db;
use crate::store::History;
use crate::theme::{self, Mode, Theme};
use crate::utils::keep_place;
use crate::{store, ui};
use clipboard_rs::ClipboardContext;
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// 面板要主循环代劳的事。开窗归主循环 —— 它持有弹窗句柄，
/// 面板自己开一个的话主循环不知道，下次热键会再开一个。
pub enum Cmd {
    ShowHistory,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Recent,
    Settings,
}

pub struct Panel {
    db: Db,
    history: History,
    clip: ClipboardContext,
    cmd: Sender<Cmd>,
    /// 刚从历史写回的是哪条，见 app.rs 的 from_history
    restored: Arc<Mutex<Option<i64>>>,
    mode: Mode,
    tab: Tab,
    /// 最近列表里鼠标指到的那条，⏎ 作用在它上面
    selected: usize,
    /// 切页次数。0 = 面板刚打开，此时**不能播动画** —— 动画元素首次出现时
    /// gpui 会把它当成一次切页，从另一页滑进来，看着就是「设置→最近」自己动了一下。
    /// 每次切页 +1 也用作动画 id：id 只按目标页取的话，A→B→A 会复用元素、动画不重跑。
    anim_seq: u64,
    /// 开机自启。真值在系统里（LaunchAgent / Run 键），这里只是缓存
    autostart: bool,
    /// 自启开关失败时的说明，显示在设置页上
    autostart_err: Option<String>,
}

impl Panel {
    pub fn new(
        db: Db,
        clip: ClipboardContext,
        cmd: Sender<Cmd>,
        restored: Arc<Mutex<Option<i64>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut history = History::load(&db).expect("读历史失败");
        history.limit = History::read_limit(&db);
        // 自启真值现查一次，日志和开关共用同一个结果
        let (rows, autostart) = (history.items.len(), autostart::enabled());
        let mode = theme::initial_mode(&db, window);
        theme::apply_component(mode, cx);

        // 点到面板外面就收起来，和弹窗同一套（PopUp 窗口失活即关）
        cx.observe_window_activation(window, |_, window, _| {
            if !window.is_window_active() {
                window.remove_window();
            }
        })
        .detach();

        let s = Self {
            db,
            history,
            clip,
            cmd,
            restored,
            mode,
            // 点图标一律落在「最近」。自验要开在设置页走 open_settings()，
            // 不在这里读环境变量 —— 否则 ROMI_PANEL=settings 起的实例，
            // 之后每次点图标都开在设置页。
            tab: Tab::Recent,
            selected: 0,
            anim_seq: 0,
            autostart,
            autostart_err: None,
        };
        log::info!("面板已建 最近 {rows} 条 自启={autostart}");
        s
    }

    /// 只给自验入口用：`ROMI_PANEL=settings` 启动时直接停在设置页截图核对。
    /// mac 拦合成鼠标事件，切页点不了（见 app.rs）。
    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.tab = Tab::Settings;
        cx.notify();
    }

    /// 主循环捕获入库后叫这里重读
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.history.reload(&self.db).is_ok() {
            self.selected = keep_place(self.selected, self.rows().len());
            cx.notify();
        }
    }

    /// 面板只摆最近几条，浏览全部走 ⌘⇧C 弹窗
    fn rows(&self) -> Vec<&crate::db::Item> {
        self.history.items.iter().take(theme::PANEL_ROWS).collect()
    }

    fn switch(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab != tab {
            log::debug!("切页 → {tab:?}");
            self.tab = tab;
            self.anim_seq += 1;
            cx.notify();
        }
    }

    fn copy(&mut self, id: i64, window: &mut Window) {
        match self.db.contents(id) {
            Ok(contents) => {
                let ok = clipboard::restore(&self.clip, &contents);
                log::info!("面板复制 id={id} 表示={} 结果={ok:?}", contents.len());
                if ok.is_ok() {
                    *self.restored.lock().unwrap() = Some(id);
                    let _ = self.history.promote(&self.db, id, crate::utils::now_secs());
                    window.remove_window();
                }
            }
            Err(e) => log::error!("面板复制 id={id} 读内容失败: {e}"),
        }
    }

    fn copy_selected(&mut self, window: &mut Window, _: &mut Context<Self>) {
        if let Some(it) = self.rows().get(self.selected) {
            let id = it.id;
            self.copy(id, window);
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        let _ = self.history.clear(&self.db);
        self.selected = keep_place(self.selected, self.rows().len());
        cx.notify();
    }

    /// 开关没翻成就不改状态：登记失败还显示成已开启，用户会以为下次开机会起来
    fn toggle_autostart(&mut self, on: bool, cx: &mut Context<Self>) {
        match autostart::set(on) {
            Ok(()) => {
                self.autostart = on;
                self.autostart_err = None;
            }
            Err(e) => {
                log::error!("自启开关没翻成 on={on}: {e}");
                self.autostart_err = Some(e);
            }
        }
        cx.notify();
    }

    /// 手选语言即固定（不再跟随系统），写库 + 全局 + 重绘。
    /// ponytail: 原生托盘菜单的文案建菜单时定死，切语言后下次启动才更新 ——
    /// 菜单现在两平台都不弹（左右键都是面板），不值得为它加重建逻辑。
    fn set_lang(&mut self, lang: crate::i18n::Lang, cx: &mut Context<Self>) {
        let v = if lang == crate::i18n::Lang::En {
            "en"
        } else {
            "zh"
        };
        let _ = self.db.set_setting("lang", v);
        crate::i18n::set(lang);
        log::info!("界面语言改为 {v}");
        cx.notify();
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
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

    // ---------- 渲染 ----------

    fn head(&self) -> AnyElement {
        div()
            .h(px(theme::PANEL_HEAD_H))
            .flex_none()
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::BOLD)
                    .child("Romi"),
            )
            .into_any_element()
    }

    fn tabs(&self, t: Theme, cx: &mut Context<Self>) -> AnyElement {
        // 轨道内宽 = 面板宽 - 两侧留白 - 轨道内边距；两格等分
        let cell = (theme::PANEL_W - 2. * theme::PANEL_PAD - 6.) / 2.;
        let to = if self.tab == Tab::Recent {
            3.
        } else {
            3. + cell
        };
        let from = if self.tab == Tab::Recent {
            3. + cell
        } else {
            3.
        };
        let anim =
            Animation::new(Duration::from_millis(theme::PANEL_ANIM_MS)).with_easing(ease_in_out);

        let label = |this: &Self, tab: Tab, text: &'static str, cx: &mut Context<Self>| {
            let on = this.tab == tab;
            div()
                .id(ElementId::Name(format!("tab-{text}").into()))
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_size(px(theme::TEXT_ROW))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on { t.ink } else { t.muted })
                .child(text)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.switch(tab, cx)),
                )
        };

        div()
            .mx(px(theme::PANEL_PAD))
            .mb_3()
            .h(px(theme::PANEL_TABS_H))
            .flex_none()
            .relative()
            .rounded(px(9.))
            .bg(t.selected)
            // 滑块先画，文字后画，文字才压在滑块上面。
            // id 带上切页序号 → 每次切页都是新元素，动画从头跑；首次打开不加动画。
            .child({
                let pill = div()
                    .absolute()
                    .top(px(3.))
                    .h(px(theme::PANEL_TABS_H - 6.))
                    .w(px(cell))
                    .rounded(px(7.))
                    .bg(t.field)
                    .left(px(to));
                if self.anim_seq == 0 {
                    pill.into_any_element()
                } else {
                    pill.with_animation(
                        ElementId::Name(format!("pill-{}", self.anim_seq).into()),
                        anim,
                        move |d, delta| d.left(px(from + (to - from) * delta)),
                    )
                    .into_any_element()
                }
            })
            .child(
                div()
                    .size_full()
                    .flex()
                    .p(px(3.))
                    .child(label(self, Tab::Recent, crate::i18n::s().tab_recent, cx))
                    .child(label(
                        self,
                        Tab::Settings,
                        crate::i18n::s().tab_settings,
                        cx,
                    )),
            )
            .into_any_element()
    }

    /// 内容区。只画当前页 —— 两页都画的话，透明那页的行仍然会接收鼠标事件，
    /// 点到看不见的条目上。淡出交给整页淡入的观感，不做交叉淡入。
    fn body(&self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let dir = if self.tab == Tab::Recent { -1. } else { 1. };
        let page = match self.tab {
            Tab::Recent => self.recent(t, window, cx),
            Tab::Settings => self.settings(t, cx),
        };
        div()
            .mx(px(theme::PANEL_PAD))
            .mb_3()
            .h(px(theme::PANEL_BODY_H))
            .flex_none()
            .relative()
            .overflow_hidden()
            .child({
                let sheet = div().absolute().top_0().size_full();
                if self.anim_seq == 0 {
                    sheet.child(page).into_any_element()
                } else {
                    sheet
                        .with_animation(
                            ElementId::Name(format!("page-{}", self.anim_seq).into()),
                            Animation::new(Duration::from_millis(theme::PANEL_ANIM_MS))
                                .with_easing(ease_in_out),
                            move |d, delta| {
                                d.left(px(theme::PANEL_SLIDE * dir * (1. - delta)))
                                    .opacity(delta)
                            },
                        )
                        .child(page)
                        .into_any_element()
                }
            })
            .into_any_element()
    }

    fn recent(&self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows();
        let total = self.history.items.len();
        let mut list = div().flex().flex_col();
        if rows.is_empty() {
            list = list.child(
                div()
                    .h(px(theme::PANEL_ROW_H * 2.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(t.muted)
                    .child(crate::i18n::s().empty),
            );
        }
        for (ix, it) in rows.iter().enumerate() {
            list = list.child(self.row(t, it, ix, window, cx));
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(list)
            .child(
                div()
                    .mt_2()
                    .text_size(px(theme::TEXT_META))
                    .text_color(t.muted)
                    .child(
                        crate::i18n::s()
                            .recent_count
                            .replace("{}", &total.to_string()),
                    ),
            )
            .child(
                div()
                    .id("clear")
                    .mt_2()
                    .h(px(theme::PANEL_ROW_H))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|d| d.bg(t.selected))
                    .child(theme::icon(theme::I_TRASH, 15., t.accent))
                    .child(
                        div()
                            .flex_1()
                            .text_color(t.accent)
                            .child(crate::i18n::s().clear),
                    )
                    .child(
                        div()
                            .text_size(px(theme::TEXT_META))
                            .text_color(t.muted)
                            .child(crate::i18n::s().keep_pinned),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.clear(cx)),
                    ),
            )
            .into_any_element()
    }

    fn row(
        &self,
        t: Theme,
        it: &crate::db::Item,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = it.id;
        let on = ix == self.selected;
        let path = match it.kind.as_str() {
            "Files" => theme::I_FILE,
            "Image" => theme::I_IMAGE,
            _ => theme::I_TEXT,
        };
        let title = it
            .title
            .clone()
            .unwrap_or_else(|| crate::i18n::s().image.into());
        // 标题被省略号截断了才挂悬停提示。可用宽度 = 行宽 - 左轨 - 类型图标 - 各段 gap - 置顶图标。
        // ponytail: 按布局常量硬算，行内结构变了要跟着改 —— gpui 没有读子项实际宽度的公开 API。
        let gaps = if it.pinned { 3. } else { 2. };
        let avail = f32::from(window.viewport_size().width)
            - 2. * theme::PANEL_PAD
            - theme::RAIL
            - 15.
            - 8. * gaps
            - if it.pinned { 12. } else { 0. };
        let cut = f32::from(ui::text_w(&title, theme::TEXT_ROW, on, window, cx)) > avail;
        let weak = cx.entity().downgrade();
        let tip_title = title.clone();
        div()
            .id(ElementId::from(id as usize))
            .h(px(theme::PANEL_ROW_H))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(8.))
            .cursor_pointer()
            .bg(if on {
                t.selected
            } else if it.pinned {
                t.pinned
            } else {
                t.surface_transparent()
            })
            // 键盘用过后 gpui 默认把 hover 判成 false，这里关掉这个抑制
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            // 默认悬停 500ms 才弹，正好是「停一会儿」
            .when(cut, |d| {
                d.tooltip(move |_, cx| {
                    let text = weak
                        .upgrade()
                        .map(|e| ui::tip_text(&e.read(cx).db, id, &tip_title))
                        .unwrap_or_else(|| tip_title.clone());
                    ui::tip_view(text, t, cx)
                })
            })
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                // 只认进入：鼠标移去页脚后选中要留在最后指过的那条
                if *over {
                    this.selected = ix;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, _| {
                    this.selected = ix;
                    this.copy(id, window);
                }),
            )
            // 左轨宽度恒定，选中不产生位移
            .child(
                div()
                    .w(px(theme::RAIL))
                    .h(px(18.))
                    .flex_none()
                    .rounded(px(2.))
                    .bg(if on {
                        t.accent
                    } else {
                        t.surface_transparent()
                    }),
            )
            .child(theme::icon(path, 15., t.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                    .child(title),
            )
            .when(it.pinned, |d| {
                d.child(theme::icon(theme::I_PIN, 12., t.accent))
            })
            .into_any_element()
    }

    fn settings(&self, t: Theme, cx: &mut Context<Self>) -> AnyElement {
        let chips = div()
            .flex()
            .gap_1()
            .children(store::LIMIT_CHOICES.iter().map(|&n| {
                let on = self.history.limit == n;
                div()
                    .id(ElementId::Name(format!("limit-{n}").into()))
                    .px_2()
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .border_1()
                    .cursor_pointer()
                    .border_color(if on { t.accent } else { t.rule })
                    .bg(t.field)
                    .text_size(px(theme::TEXT_META))
                    .text_color(if on { t.accent } else { t.muted })
                    .child(n.to_string())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            let _ = this.history.set_limit(&this.db, n);
                            this.selected = keep_place(this.selected, this.rows().len());
                            cx.notify();
                        }),
                    )
            }));

        // 四块内容用 justify_between 摊开：语言行加进来后剩余空间只有 ~50，
        // 摊进三个间隙各 ~17，节奏均匀。三块时代它会把间隙撑到 70+，那时才不用。
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_between()
            .gap_2()
            .py_0p5()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(theme::TEXT_META))
                            .text_color(t.muted)
                            .child(crate::i18n::s().limit),
                    )
                    .child(chips)
                    .child(
                        div()
                            .text_size(px(theme::TEXT_META))
                            .text_color(t.muted)
                            .child(crate::i18n::s().limit_hint),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(theme::PANEL_ROW_H))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(theme::icon(theme::I_BOOT, 15., t.muted))
                            .child(div().flex_1().child(crate::i18n::s().autostart))
                            .child(
                                Switch::new("panel-autostart")
                                    .checked(self.autostart)
                                    .color(t.accent)
                                    .accessibility_label(crate::i18n::s().autostart)
                                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                                        if *on != this.autostart {
                                            this.toggle_autostart(*on, cx);
                                        }
                                    })),
                            ),
                    )
                    .when_some(self.autostart_err.clone(), |d, e| {
                        d.child(
                            div()
                                .text_size(px(theme::TEXT_META))
                                .text_color(t.accent)
                                .child(e),
                        )
                    }),
            )
            .child(
                div()
                    .h(px(theme::PANEL_ROW_H))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(theme::icon(theme::I_TEXT, 15., t.muted))
                    .child(div().flex_1().child(crate::i18n::s().language))
                    .children(
                        [
                            (crate::i18n::Lang::Zh, "中文"),
                            (crate::i18n::Lang::En, "English"),
                        ]
                        .map(|(lang, label)| {
                            let on = crate::i18n::current() == lang;
                            div()
                                .id(ElementId::Name(format!("lang-{lang:?}").into()))
                                .px_2()
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .rounded(px(7.))
                                .border_1()
                                .cursor_pointer()
                                .border_color(if on { t.accent } else { t.rule })
                                .bg(t.field)
                                .text_size(px(theme::TEXT_META))
                                .text_color(if on { t.accent } else { t.muted })
                                .child(label)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.set_lang(lang, cx);
                                    }),
                                )
                        }),
                    ),
            )
            .child(
                div()
                    .h(px(theme::PANEL_ROW_H))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(theme::icon(theme::I_KEYBOARD, 15., t.muted))
                    .child(div().flex_1().child(crate::i18n::s().hotkey))
                    .child(kbd(
                        if cfg!(target_os = "macos") {
                            "⌘⇧C"
                        } else {
                            "Ctrl⇧C"
                        },
                        t,
                    )),
            )
            .into_any_element()
    }

    fn footer(&self, t: Theme, cx: &mut Context<Self>) -> AnyElement {
        let dark = self.mode == Mode::Dark;
        div()
            .flex_none()
            .border_t_1()
            .border_color(t.rule)
            .px(px(theme::PANEL_PAD))
            .py_2()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(theme::icon(theme::I_MOON, 15., t.muted))
                    .child(div().flex_1().child(crate::i18n::s().dark))
                    .child(
                        Switch::new("panel-dark")
                            .checked(dark)
                            .color(t.accent)
                            .accessibility_label(crate::i18n::s().dark)
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                if *on != (this.mode == Mode::Dark) {
                                    this.toggle_theme(cx);
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("open-history")
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .child(theme::icon(theme::I_OPEN, 15., t.muted))
                            .child(div().flex_1().child(crate::i18n::s().open_history))
                            .child(kbd(
                                if cfg!(target_os = "macos") {
                                    "⌘⇧C"
                                } else {
                                    "Ctrl⇧C"
                                },
                                t,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, _| {
                                    let _ = this.cmd.send(Cmd::ShowHistory);
                                    window.remove_window();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("quit")
                            .flex()
                            .items_center()
                            .gap_1()
                            .pl_3()
                            .cursor_pointer()
                            .text_color(t.muted)
                            .child(theme::icon(theme::I_POWER, 15., t.muted))
                            .child(crate::i18n::s().quit)
                            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.quit())),
                    ),
            )
            .into_any_element()
    }
}

fn kbd(label: &'static str, t: Theme) -> impl IntoElement {
    div()
        .px_1()
        .h(px(16.))
        .flex()
        .items_center()
        .rounded(px(3.))
        .border_1()
        .border_color(t.rule)
        .bg(t.field)
        .text_size(px(theme::TEXT_META))
        .text_color(t.muted)
        .child(label)
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::of(self.mode);
        let head = self.head();
        let tabs = self.tabs(t, cx);
        let body = self.body(t, window, cx);
        let footer = self.footer(t, cx);
        div()
            .key_context("RomiPanel")
            .size_full()
            .flex()
            .flex_col()
            .rounded(px(theme::PANEL_RADIUS))
            .overflow_hidden()
            .bg(t.paper)
            .text_color(t.ink)
            .text_size(px(theme::TEXT_ROW))
            .on_action(cx.listener(|_, _: &ui::Dismiss, window, _| window.remove_window()))
            .on_action(cx.listener(|this, _: &ui::Copy, window, cx| this.copy_selected(window, cx)))
            .child(head)
            .child(tabs)
            .child(body)
            .child(footer)
    }
}
