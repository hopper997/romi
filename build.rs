fn main() {
    // 只有 Windows 需要把图标编进 exe；mac 的图标在 .app 的 Resources 里。
    // 用 CARGO_CFG_TARGET_OS 而不是 cfg!：build.rs 自己是为宿主编译的，
    // cfg!(target_os) 在交叉编译时说的是宿主，不是目标。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=icon/Romi.ico");
        winresource::WindowsResource::new()
            .set_icon("icon/Romi.ico")
            .compile()
            .expect("嵌入 exe 图标失败");
    }
}
