//! ⌘⌫ 删除条目的按键拦截。判定与安装都在这里，含它的单元测试。

use gpui_kit::*;

use super::popup::Popup;

/// 装上 ⌘⌫ 的拦截，返回的订阅必须存进 Popup —— interceptor 是 App 级的，
/// 弹窗 drop 时要跟着注销，否则每次唤起都留一个常驻拦截。
pub(super) fn install(cx: &mut Context<Popup>) -> Subscription {
    // ⌘⌫ 删除条目。**不能用 keybinding，也不能用 capture_key_down**：
    // mac 上 Cmd 组合走 performKeyEquivalent，被输入框的 cmd-backspace =
    // DeleteToBeginningOfLine 直接消费成 action，KeyDownEvent 根本不派发；
    // 而焦点常驻搜索框，我们 "Romi" context 的绑定永远轮不到。
    //
    // 落点是 intercept_keystrokes：它跑在 action 派发**之前**，stop_propagation
    // 挡住输入框把 ⌘⌫ 执行成 DeleteToBeginningOfLine（搜索词被清空）。
    // **挡和删必须在这里一起做完**：被 interceptor 消费掉的按键不会再进
    // observe_keystrokes（gpui-pre app.rs:2966 明说，window.rs:7045 消费后直接
    // return），只挡不做等于把删除也一起挡掉了。
    let this = cx.entity().downgrade();
    cx.intercept_keystrokes(move |e, _window, cx| {
        if !is_delete_keystroke(&e.keystroke) {
            return;
        }
        cx.stop_propagation();
        if let Some(entity) = this.upgrade() {
            entity.update(cx, |p, cx| p.delete_selected(cx));
        }
    })
}

/// ⌘⌫(mac) / Ctrl+⌫(win)：删除条目的按键。
/// Windows 的 Ctrl 是 `control`，`platform` 是 Win 键，别弄反。
fn is_delete_keystroke(k: &Keystroke) -> bool {
    let m = k.modifiers;
    // Windows 页脚标的是 Ctrl Del，Backspace 也一并认（两种习惯都有人用）
    let key_ok = k.key == "backspace" || (cfg!(not(target_os = "macos")) && k.key == "delete");
    if !key_ok || m.alt {
        return false;
    }
    #[cfg(target_os = "macos")]
    return m.platform && !m.control;
    #[cfg(not(target_os = "macos"))]
    return m.control && !m.platform;
}

#[cfg(test)]
mod tests {
    /// 删除键的判定：认平台主修饰键，放过 ⌥⌫（删词）和裸 ⌫（删字符）。
    #[test]
    fn test_is_delete_keystroke() {
        use gpui_kit::{Keystroke, Modifiers};
        let k = |m: Modifiers| Keystroke {
            modifiers: m,
            key: "backspace".into(),
            key_char: None,
        };
        let primary = if cfg!(target_os = "macos") {
            Modifiers {
                platform: true,
                ..Default::default()
            }
        } else {
            Modifiers {
                control: true,
                ..Default::default()
            }
        };
        assert!(super::is_delete_keystroke(&k(primary)));
        // Windows 的 Ctrl+Delete 也认；mac 的 ⌘Delete 不认（没这个习惯）
        let del = Keystroke {
            modifiers: primary,
            key: "delete".into(),
            key_char: None,
        };
        assert_eq!(
            super::is_delete_keystroke(&del),
            cfg!(not(target_os = "macos"))
        );
        // 裸 ⌫ 和 ⌥⌫ 留给输入框
        assert!(!super::is_delete_keystroke(&k(Modifiers::default())));
        assert!(!super::is_delete_keystroke(&k(Modifiers {
            alt: true,
            ..primary
        })));
        // 另一个平台的修饰键不该误触发
        let other = if cfg!(target_os = "macos") {
            Modifiers {
                control: true,
                ..Default::default()
            }
        } else {
            Modifiers {
                platform: true,
                ..Default::default()
            }
        };
        assert!(!super::is_delete_keystroke(&k(other)));
    }
}
