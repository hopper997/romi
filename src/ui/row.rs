//! 历史列表的一行：缩略图 / 类型图标 / 标题 / 悬停选中。
//! 视觉规则全在 theme.rs，这里只组装。

use crate::theme::{self, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::Arc;

use super::popup::Popup;

impl Popup {
    pub(super) fn render_row(
        &mut self,
        t: Theme,
        id: i64,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let item = self.history.items.iter().find(|i| i.id == id);
        let kind = item.map(|i| i.kind.clone()).unwrap_or_default();
        let title = item.and_then(|i| i.title.clone()).unwrap_or_default();
        let pinned = item.map(|i| i.pinned).unwrap_or(false);
        let thumb = if kind == "Image" {
            self.thumb(id)
        } else {
            None
        };
        let is_selected = ix == self.selected;

        // 三态：悬停优先，指到置顶行也回统一 selected 灰；
        // 未悬停时置顶行用暖底。选中仍由左轨 + 加粗表达。
        let surface = if is_selected {
            t.selected
        } else if pinned {
            t.pinned
        } else {
            t.paper
        };

        // 图片行给一块大预览（Maccy 那样），但高度写死：
        // 所有图片占一样大的地方，长图不会把列表撑开。
        let big = thumb.is_some();
        let row_h = if big { theme::IMG_ROW_H } else { theme::ROW_H };

        // 标题被省略号截断了才挂悬停提示。图片行不摆文字，没有提示。
        // ponytail: 可用宽度按布局常量硬算（行宽 - 左轨 - 内边距 - 缩略图 - 各段 gap - 置顶），
        // 行内结构变了要跟着改 —— gpui 没有读子项实际宽度的公开 API。
        let gaps = if pinned { 3. } else { 2. };
        let avail = f32::from(window.viewport_size().width)
            - theme::RAIL
            - 8.
            - 12.
            - theme::THUMB
            - 8. * gaps
            - if pinned { 12. } else { 0. };
        let cut = !big
            && !title.is_empty()
            && f32::from(super::text_w(
                &title,
                theme::TEXT_ROW,
                is_selected,
                window,
                cx,
            )) > avail;
        let weak = cx.entity().downgrade();
        let tip_title = title.clone();

        let leading = match thumb {
            Some(data) => img(ImageSource::Render(data))
                .w(px(theme::IMG_MAX_W))
                .h(px(theme::IMG_ROW_H - 2. * theme::IMG_PAD))
                .object_fit(ObjectFit::Contain)
                .rounded(px(4.))
                .flex_none()
                .into_any_element(),
            None => {
                let path = match kind.as_str() {
                    "Files" => theme::I_FILE,
                    "Image" => theme::I_IMAGE,
                    _ => theme::I_TEXT,
                };
                div()
                    .size(px(theme::THUMB))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(theme::icon(path, 14., t.rule))
                    .into_any_element()
            }
        };

        div()
            .id(ElementId::from(id as usize))
            .w_full()
            .h(px(row_h))
            .flex_none()
            .flex()
            .items_center()
            .bg(surface)
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                // 只认进入，不认离开：鼠标移出列表（去搜索框、去页脚）后选中要留在
                // 最后指过的那条，否则 ⌘P / ⌘⌫ 又没作用对象了。
                // 跨行移动时 gpui 可能先发新行 enter 再发旧行 leave，忽略 leave 也就免疫了。
                if *over {
                    log::debug!(
                        "悬停 ix={ix} id={}",
                        this.ids.get(ix).copied().unwrap_or(-1)
                    );
                    this.selected = ix;
                    cx.notify();
                }
            }))
            // gpui 默认在「最后一次输入是键盘」时把 hover 判成 false。
            // 弹窗焦点常驻搜索框，打完字鼠标扫列表就一直没有悬停反馈 —— 关掉这个抑制。
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            // 默认悬停 500ms 才弹，正好是「停一会儿」
            .when(cut, |d| {
                d.tooltip(move |_, cx| {
                    let text = weak
                        .upgrade()
                        .map(|e| super::tip_text(&e.read(cx).db, id, &tip_title))
                        .unwrap_or_else(|| tip_title.clone());
                    super::tip_view(text, t, cx)
                })
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.selected = this.ids.iter().position(|&i| i == id).unwrap_or(0);
                    this.copy_selected(window, cx);
                }),
            )
            // 左轨：未选中时占位透明，宽度恒定，选中不产生位移
            .child(
                div()
                    .w(px(theme::RAIL))
                    .h_full()
                    .flex_none()
                    .bg(if is_selected {
                        t.accent
                    } else {
                        t.surface_transparent()
                    }),
            )
            .child(
                div()
                    .flex_1()
                    // 每层 flex 都要 min_w_0，否则子项按内容宽度撑开、截断永远不触发
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .pr_3()
                    .child(leading)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(is_selected, |d| d.font_weight(FontWeight::MEDIUM))
                            // 有大预览就不摆文字，尺寸数字更是没用。
                            .child(if big {
                                String::new()
                            } else if title.is_empty() {
                                crate::i18n::s().image.to_string()
                            } else {
                                title
                            }),
                    )
                    .when(pinned, |d| {
                        d.child(theme::icon(theme::I_PIN, 12., t.accent))
                    }),
            )
            .into_any_element()
    }

    /// 缩略图只在首次画到这一行时读一次 BLOB + 解码，之后命中缓存。
    /// 同一条 id 的内容不会变（去重只刷时间），所以不用失效。
    fn thumb(&mut self, id: i64) -> Option<Arc<RenderImage>> {
        if !self.thumbs.contains_key(&id) {
            let png = crate::formats::PNG_FORMATS
                .iter()
                .find_map(|f| self.db.content(id, f).ok().flatten());
            let small = png.and_then(|b| super::thumbnail(&b)).map(Arc::new);
            match &small {
                Some(t) => log::debug!("缩略图 id={id} 降到 {:?}", t.size(0)),
                None => log::warn!("缩略图解不开 id={id}，退回类型图标"),
            }
            self.thumbs.insert(id, small);
        }
        self.thumbs.get(&id).cloned().flatten()
    }
}
