//! 开机自启。mac 走 `SMAppService.mainAppService`，Windows 写 HKCU 的 Run 键。
//!
//! **真值以系统里的登记为准**，不另存数据库 —— 用户可能自己在系统设置里关掉，
//! 库里存一份就会和实际状态对不上。
//!
//! mac 为什么不用手写 LaunchAgent plist：那样虽然能自启，但**系统设置 →「登录时打开」
//! 里根本不会出现这个 App**（那个列表只认 SMAppService / 登录项，不扫 LaunchAgents 目录），
//! 用户无法核对也无法从系统里关。SMAppService 注册的才是「登录项」，会显示成「应用程序」。

/// 旧版本手写的 LaunchAgent（不在系统设置里显示），升级时顺手清掉，
/// 否则两套自启并存，登录时会起两个 Romi。
#[cfg(target_os = "macos")]
fn remove_legacy_agent() {
    let p = std::path::PathBuf::from(std::env::var_os("HOME").expect("没有 HOME"))
        .join("Library/LaunchAgents/com.romi.clipboard.plist");
    if p.exists() {
        let _ = std::process::Command::new("launchctl")
            .args(["unload", "-w"])
            .arg(&p)
            .output();
        let _ = std::fs::remove_file(&p);
    }
}

/// 当前是否已登记开机自启
pub fn enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2_service_management::SMAppServiceStatus as S;
        // RequiresApproval = 已登记但用户在系统设置里关掉了，开关要显示成关
        matches!(
            unsafe { objc2_service_management::SMAppService::mainAppService().status() },
            S::Enabled
        )
    }
    #[cfg(target_os = "windows")]
    {
        reg()
            .args(["query", KEY, "/v", VALUE])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// 开/关。失败返回 Err(给人看的一句话)，调用方据此决定开关要不要翻。
pub fn set(on: bool) -> Result<(), String> {
    let r = set_inner(on);
    match &r {
        Ok(()) => log::info!("开机自启 → {on}"),
        Err(e) => log::error!("开机自启设成 {on} 失败: {e}"),
    }
    r
}

fn set_inner(on: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("拿不到程序路径: {e}"))?;
    let exe = exe.to_string_lossy().to_string();

    #[cfg(target_os = "macos")]
    {
        let _ = exe;
        remove_legacy_agent();
        let r = if on {
            unsafe {
                objc2_service_management::SMAppService::mainAppService().registerAndReturnError()
            }
        } else {
            unsafe {
                objc2_service_management::SMAppService::mainAppService().unregisterAndReturnError()
            }
        };
        r.map_err(|e| {
            format!(
                "{}（请从 Romi.app 启动，而不是直接跑二进制）",
                e.localizedDescription()
            )
        })
    }
    #[cfg(target_os = "windows")]
    {
        // 用系统自带的 reg.exe，省一个注册表 API 的 feature
        let out = if on {
            reg()
                .args(["add", KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &exe, "/f"])
                .output()
        } else {
            reg().args(["delete", KEY, "/v", VALUE, "/f"]).output()
        };
        match out {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(format!(
                "改注册表失败: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )),
            Err(e) => Err(format!("调 reg.exe 失败: {e}")),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (on, exe);
        Err("这个平台还没做开机自启".into())
    }
}

#[cfg(target_os = "windows")]
const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(target_os = "windows")]
const VALUE: &str = "Romi";

/// reg.exe 默认会弹个控制台黑框，托盘程序不能闪这一下
#[cfg(target_os = "windows")]
fn reg() -> std::process::Command {
    use std::os::windows::process::CommandExt as _;
    let mut c = std::process::Command::new("reg");
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    /// 真的注册/注销本机登录项，跑完还原。需要真实剪贴板之外的系统权限，故 ignore。
    /// **从 .app bundle 里跑才有效**：裸二进制没有 bundle，register 会报签名/找不到。
    #[test]
    #[ignore]
    fn test_autostart_roundtrip() {
        let was = super::enabled();
        if let Err(e) = super::set(true) {
            eprintln!("注册失败（多半是没从 .app 启动）：{e}");
            return;
        }
        assert!(super::enabled(), "开了却没登记上");
        super::set(false).unwrap();
        assert!(!super::enabled(), "关了却还留着");
        if was {
            super::set(true).unwrap();
        }
    }
}
