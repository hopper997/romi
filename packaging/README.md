# 打包

## macOS（本机就能出）

```bash
cargo build --release
APP=Romi.app
mkdir -p "$APP/Contents/MacOS"
cp target/release/romi "$APP/Contents/MacOS/romi"
cp packaging/Info.plist "$APP/Contents/Info.plist"
mkdir -p "$APP/Contents/Resources"
cp icon/Romi.icns "$APP/Contents/Resources/Romi.icns"
codesign --force --deep --sign - "$APP"      # ad-hoc 签名，本机可跑
ditto -c -k --sequesterRsrc --keepParent "$APP" Romi-macOS-arm64.zip
```

`LSUIElement=true` + 代码里的 `set_activation_policy(Accessory)` 让它只在托盘出现，不占 Dock。
只靠 plist 不够：gpui 启动时会把策略改回 Regular，见 CLAUDE.md。
ad-hoc 签名只能自己用；发给别人要 Developer ID 签名 + 公证，否则 Gatekeeper 拦。
签名的免费边界（mac 没有、Windows 走 SignPath Foundation）与用户放行步骤见 [README](../README.zh-CN.md#签名)。

## Windows（**不能在 mac 上交叉编译**）

`gpui-pre-windows/build.rs` 在 release 下必须调 Windows SDK 的 `fxc.exe` 编译 HLSL 着色器，
mac 上没有这个工具，`cargo xwin` 也过不去（xwin 只下 CRT/SDK 的头和库，不含 fxc）。

两条路：

1. **在 Windows 机器上直接构建**（推荐，装了 VS Build Tools + Windows SDK 就行）：
   ```powershell
   cargo build --release
   # 产物：target\release\romi.exe
   ```
2. **GitHub Actions**：`.github/workflows/build.yml` 里的 `windows` job 跑在 `windows-latest`，
   自带 SDK。推个 `v*` tag 或在 Actions 页手动触发，产物在 artifact `romi-windows-x64`。

`build.rs` 用 winresource 把 `icon/Romi.ico` 编进 exe，资源管理器和任务栏才有图标。
它只在 `CARGO_CFG_TARGET_OS=windows` 时动作，mac 构建会跳过。

Windows 侧代码尚未经过实机验证，第一次跑重点看：
剪贴板多格式捕获、图片写回、`Ctrl+Shift+C` 在鼠标位置弹窗、混合 DPI 下的落点。

## 发版

发布说明存在 `packaging/notes/vX.Y.Z.md`，**用附注 tag 把它带上去**，CI 会拿 tag 正文当 Release 正文：

```bash
# 版本号三处要一致：Cargo.toml / Cargo.lock / packaging/Info.plist 的两个 CFBundle*Version
git tag -a v0.1.1 -F packaging/notes/v0.1.1.md
git push origin v0.1.1
```

- **轻量 tag（`git tag v0.1.1`）没有正文**，CI 会退化成用它指向的 commit 说明。要写变更内容就得用 `-a`。
- workflow 改动要**先推到 master 再打 tag** —— CI 读的是 tag 指向那个提交里的 workflow 版本。
- 已推过的 tag 重推会被拒；改说明用 `gh release edit <tag> --notes-file <file>`，别强推覆盖已发布的 tag。

## 图标资源（`icon/`）

| 文件 | 用途 |
|---|---|
| `clipboard-list.svg` | 托盘图标的唯一来源。`tray.rs` 用 `include_str!` 编进二进制，resvg 栅格化成纯黑 + alpha，mac 走 template image 由系统反色 |
| `Romi.png` | 应用图标主图，1024×1024，**四角必须透明** |
| `Romi.icns` | mac .app 图标，由 `Romi.png` 生成 |
| `Romi.ico` | Windows exe 图标，含 16/24/32/48/64/128/256 七档 BMP+alpha 条目 |

改图标时改 `Romi.png`，然后重生成另外两个：

```bash
# mac：sips 出各档尺寸，iconutil 合成 icns（都是系统自带）
# sips 不会自动建目录，先 mkdir，否则 iconutil 报 "Iconset not found"
D=$(mktemp -d) && mkdir -p "$D/Romi.iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s icon/Romi.png --out "$D/Romi.iconset/icon_${s}x${s}.png"
  sips -z $((s*2)) $((s*2)) icon/Romi.png --out "$D/Romi.iconset/icon_${s}x${s}@2x.png"
done
iconutil -c icns "$D/Romi.iconset" -o icon/Romi.icns

# 两个平台一起出：packaging/mkicon.swift 从原图直接出 Romi.png(1024) + Romi.ico
swiftc -O packaging/mkicon.swift -o /tmp/mkicon
/tmp/mkicon 原始2048图.png /tmp/out
```

`mkicon.swift` 做三件事，少一件图标就废（细节见脚本头注释）：

1. **从四边洪水填充抠背景**，判据是「非蓝」而不是「近白」—— 原图右下角有米色投影，
   近白阈值漏掉它，残留的不透明块还会把填充挡在外面。只清与边缘连通的像素，
   全局阈值会把蓝色块内部的白色字形一起打穿。
2. **清像素时 RGB 和 alpha 一起归零**。上下文是 `premultipliedLast`，只置 alpha=0
   会留下 RGB>alpha 的非法预乘数据，缩放时 CoreGraphics 把整张图当不透明，白底原样回来。
3. **按主体包围盒裁掉留白**，外扩 `side/8`，主体约占画布 80%（macOS 图标网格惯例）。
   原图主体只占 53%，直接缩到 1024 就是「图标一圈空白」。

脚本出 1024 图前有自检：四角 alpha 必须为 0，不满足直接 `precondition` 失败退出。
自检的读回上下文必须 `setBlendMode(.copy)` —— 默认 src-over 会跳过全透明源像素，
缓冲原样不动，读回来的值分不清「真透明」还是「压根没画」。
