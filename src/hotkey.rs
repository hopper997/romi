//! 全局快捷键。注册后事件从 GlobalHotKeyEvent::receiver() 取，主循环轮询。

use global_hotkey::{
    GlobalHotKeyManager,
    hotkey::{Code, HotKey, Modifiers},
};

/// manager 必须活着 —— drop 掉热键就注销了。
/// 只有一个热键，事件不必区分 id。
pub fn register() -> Result<GlobalHotKeyManager, String> {
    let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    let mods = Modifiers::META | Modifiers::SHIFT;
    #[cfg(not(target_os = "macos"))]
    let mods = Modifiers::CONTROL | Modifiers::SHIFT;
    manager
        .register(HotKey::new(Some(mods), Code::KeyC))
        .map_err(|e| e.to_string())?;
    log::info!(
        "热键已注册 {}",
        if cfg!(target_os = "macos") {
            "⌘⇧C"
        } else {
            "Ctrl+Shift+C"
        }
    );
    Ok(manager)
}
