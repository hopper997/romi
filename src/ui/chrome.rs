//! 弹窗的固定构件：顶部搜索条与底部快捷键页脚。

use crate::theme::{self, Theme};
use gpui_kit::component::input::Input;
use gpui_kit::*;

use super::popup::Popup;

impl Popup {
    pub(super) fn header(&self, t: Theme) -> impl IntoElement {
        div()
            .h(px(theme::HEADER_H))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .bg(t.field)
            .border_b_1()
            .border_color(t.rule)
            .child(theme::icon(theme::I_SEARCH, 14., t.muted))
            .child(
                div().flex_1().child(
                    Input::new(&self.search)
                        .appearance(false)
                        .bordered(false)
                        .cleanable(false),
                ),
            )
    }
}

/// 快捷键页脚。⏎ 是主操作，用强调色描边和文字，其余中性。
pub(super) fn footer(t: Theme) -> impl IntoElement {
    let key = |label: &'static str, primary: bool| {
        div()
            .px_1()
            .h(px(16.))
            .flex()
            .items_center()
            .rounded(px(3.))
            .border_1()
            .border_color(if primary { t.accent } else { t.rule })
            .bg(if primary { t.paper } else { t.field })
            .text_size(px(theme::TEXT_META))
            .text_color(if primary { t.accent } else { t.muted })
            .child(label)
    };
    let group = |k: AnyElement, word: &'static str| {
        div().flex().items_center().gap_1().child(k).child(
            div()
                .text_size(px(theme::TEXT_META))
                .text_color(t.muted)
                .child(word),
        )
    };

    div()
        .h(px(theme::FOOTER_H))
        .flex_none()
        .flex()
        .items_center()
        // 每组内部紧挨（gap_1），组之间拉开，三组才读得成三个词
        .gap_3()
        .px_3()
        .border_t_1()
        .border_color(t.rule)
        .child(group(
            key("⏎", true).into_any_element(),
            crate::i18n::s().copy,
        ))
        .child(group(
            key(
                if cfg!(target_os = "macos") {
                    "⌘P"
                } else {
                    "Ctrl P"
                },
                false,
            )
            .into_any_element(),
            crate::i18n::s().pin,
        ))
        .child(group(
            key(
                if cfg!(target_os = "macos") {
                    "⌘⌫"
                } else {
                    "Ctrl Del"
                },
                false,
            )
            .into_any_element(),
            crate::i18n::s().delete,
        ))
}
