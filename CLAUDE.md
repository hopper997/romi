# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Romi 是一个仿 Maccy 的剪贴板历史工具，Rust + gpui-kit，目标平台 **macOS 与 Windows**。
代码注释与面向用户的文案一律中文；标识符（含测试函数名）一律英文。

## 常用命令

```bash
cargo build                       # 调试构建
cargo run                         # 起托盘 + 弹窗（mac 收全局热键**不需要**任何权限，见下）
cargo test                        # 全部单元测试（纯逻辑，不碰真实剪贴板/GUI）
cargo test test_capture_dedup_trim_pin          # 跑单个测试
cargo test test_                  # 按前缀筛出全部测试
cargo test test_place             # 唤起位置几何：四角 / 多屏负坐标 / 屏间缝隙 / 小屏
cargo test test_dump_formats -- --ignored --nocapture   # 打印当前剪贴板的所有格式名（排查平台差异用）
cargo test clipboard -- --ignored --nocapture           # 富文本保真往返（会临时改写真实剪贴板，跑完还原）
ROMI_THEME=dark cargo run         # 临时覆盖主题，不写回数据库
ROMI_DEBUG=1 ROMI_PANEL=1 cargo run          # 启动直接开托盘面板（自验入口，见下）
ROMI_DEBUG=1 ROMI_PANEL=settings cargo run   # 同上，直接开在「设置」页
ROMI_DEBUG=1 ROMI_POPUP=1 cargo run          # 启动直接开 ⌘⇧C 弹窗（自验列表改动用）
tail -f ~/Library/Application\ Support/romi/logs/romi-$(date +%F).log   # 看日志（ROMI_DEBUG=1 才有 Debug 行）
```

测试函数统一 `test_` 前缀。两个 `#[ignore]` 测试需要真实剪贴板，不进 CI 常规跑。

数据库位置：mac `~/Library/Application Support/romi/romi.sqlite`，Windows `%APPDATA%\romi\romi.sqlite`。
排查时直接 `sqlite3` 查 `items` / `contents` / `settings` 三张表。

## 架构主线

一条历史的生命周期：

```
clipboard::capture()  →  Vec<(format: String, bytes: Vec<u8>)>   ← 平台差异全部止步于此
store::preview()      →  Preview::{Text,Image,Files} → kind()/title() 派生列
store::History        →  hash 去重 / touch / insert / trim / 内存列表
db::{items,contents}  →  一条历史 = 一行 items + 多行 contents（每种表示一行 BLOB）
ui::Popup             →  只读 items 的 title/kind 画列表，选中时才读 BLOB
```

**核心不变量：存平台原生格式名 + 原始字节，写回时原样塞回，绝不转换。**
`store` / `ui` 看到的统一是 `(format, bytes)`，不认识任何平台概念。
任何新增的平台特例都必须落在 `clipboard.rs` 里，不要外溢。

### 文件分层

```
src/
├── main.rs           入口装配：建库路径/剪贴板监听/热键/托盘，起 app::run
├── app.rs            主循环：60ms 轮询剪贴板 mpsc / 热键 / 托盘菜单 / 托盘点击 / 面板 Cmd
├── window.rs         唤起=重建：show() 弹窗 + show_panel() 托盘面板
├── utils/            跨模块小工具，按功能分文件（mod.rs 统一 re-export）
│   ├── paths.rs      data_dir / log_dir
│   ├── time.rs       now_secs / 本地时区偏移（init_local_offset）
│   ├── list.rs       keep_place：列表重排后选中落在哪
│   └── logger.rs     log 门面的落盘实现：一天一文件 / 留 7 天
├── autostart.rs      开机自启：mac SMAppService 登录项 / Windows HKCU Run 键
├── formats.rs        平台格式名与分类名单（TEXT/IMAGE/PNG/FILE_FORMATS）
├── ui/
│   ├── mod.rs        actions! + 键位绑定 + 导出 Popup + 悬停提示 Tip / 文本量宽
│   ├── popup.rs      弹窗状态与交互：搜索/复制/置顶/删除/主题
│   ├── keys.rs       ⌘⌫ 拦截：判定 + install()
│   ├── row.rs        历史行渲染：缩略图/左轨/标题/时间/hover 选中/截断提示
│   └── chrome.rs     搜索条 header + 快捷键页脚 footer
├── tray/
│   ├── mod.rs        导出
│   ├── build.rs      托盘图标栅格化 + 右键原生菜单 + 菜单项 id 常量
│   ├── actions.rs    原生菜单分派：清空历史/主题/上限/退出
│   └── panel.rs      左键自绘面板：概览/设置两页 + 切页动画 + Cmd
├── store/
│   ├── mod.rs        History 策略 + hash_of / is_duplicate / dedup_files
│   └── preview.rs    Preview 派生：preview() / kind() / title()
├── clipboard.rs      捕获 / 写回 / 监听 —— 平台差异唯一落点，**不拆**
├── db.rs             只有 SQL
├── place.rs          位置几何：place() 弹窗 / panel_at() 面板 / scale_for_physical()
├── theme.rs          亮暗配色 + 全部尺寸令牌 + 图标 path
└── hotkey.rs         全局热键注册
```

依赖方向无环：`main → app → {window, tray::actions, ui, store, clipboard}`；
`ui → {store, clipboard, theme, formats, util}`；`tray::actions → {store, ui, db}`；
`tray::panel → {store, clipboard, theme, ui, db, util}`；`window → {tray::panel, ui, place, db}`；
`store → {db, formats}`；`utils → 无内部依赖`（谁都可以用它）。
**格式名单独放 formats.rs**，否则 clipboard 会反向依赖 store。

- `db.rs` — 只有 SQL。`PRAGMA foreign_keys = ON` 必须开（默认关），否则删 items 不会级联删 contents。
- `store/` — 只有纯逻辑，不碰 SQL 也不碰 UI，全部可 `cargo test`。`Preview` 是**派生结果不是存储形式**。
  `title` / `kind` 在入库时算好写进 items，列表渲染不必碰 BLOB。
- `clipboard.rs` — 捕获、写回、监听。所有 `#[cfg(target_os)]` 的实质分支都在这里。
  **这个文件不拆**：拆开就守不住「平台特例不外溢」这条不变量。
- `ui/` — 结构组装 + 交互 action。颜色尺寸一律引用 `theme.rs` 的具名令牌，不出现裸色值。
  **选中由鼠标悬停决定，没有键盘游标**：`on_hover` 进入时把 `selected` 设成该行下标，
  ⏎ / ⌘P / ⌘⌫ 都作用在这一条。忽略 hover 的 leave —— 鼠标移到搜索框或页脚后，
  选中要留在最后指过的那条，否则快捷键又没了作用对象。
  跨子模块访问的字段与方法标 `pub(super)`（row/chrome/keys 要读 Popup 的状态）。
- `theme.rs` — 亮/暗两套配色与全部尺寸常量。强调色（暖琥珀）只用于选中行 2px 左轨、置顶图标、⏎ 键帽，占屏 <3%。
- `place.rs` — 位置几何。`place()`（弹窗跟鼠标）/ `panel_at()`（面板贴图标）都是纯几何、可单测；
  `mouse()` / `screens()` 是平台取数，`scale_for_physical()` 把 tray 的物理像素 rect 换算成逻辑点。
- `app.rs` — 一个 60ms 轮询循环统一消费三个事件源。
  **捕获在主循环里，不在窗口里** —— 弹窗关着时复制也必须入库，窗口只负责 `reload()` 重读。
- `tray/actions.rs` — 右键原生菜单分派（见下「托盘菜单不能依赖弹窗开着」）。
- `tray/panel.rs` — 左键自绘面板（见下「托盘面板：左键自绘，右键兜底」）。

### 窗口不可移动 —— 唤起 = 重建

gpui 的 `PlatformWindow` 只有 `resize()`，没有 move/set_position；`setFrameTopLeftPoint` 只在
`open_window` 内部调一次。所以每次唤起都是 `remove_window()` + 按新 bounds `open_window()`，
代价是滚动位置重置。`QuitMode::Explicit` 必须设，否则关掉最后一个窗口就退出进程（Windows 默认如此）。
`GlobalHotKeyEvent` 按下和松开各发一次，必须过滤 `HotKeyState::Pressed`，否则连开两个窗口。

### Dock 图标：LSUIElement 会被 gpui 覆盖

gpui 在 `did_finish_launching` 里无条件按自己的 `activation_policy`（默认 `Regular`）调
`setActivationPolicy:`，把 Info.plist 的 `LSUIElement` 盖掉，应用又回到 Dock。
所以 main.rs 里必须 `cx.set_activation_policy(ActivationPolicy::Accessory)` ——
这正是 gpui 文档点名的场景：会开窗的菜单栏工具。`open_window` 不改策略，设一次即可。
验证：`lsappinfo list | grep -A5 '"Romi"'` 的 `type` 应为 `UIElement` 而非 `Foreground`。

### 热键权限：RegisterEventHotKey 不要权限

global-hotkey 在 mac 走 Carbon `RegisterEventHotKey`，**不需要辅助功能/输入监控权限**。
需要权限的是 `CGEventTapCreate`（仅媒体键才用）和合成键盘事件（`CGEventPost`，自动粘贴才用）。
注册失败只有一种常见原因：别的 App 独占占了同一组合键（`kEventHotKeyExclusive`），
目前只 eprintln 到 stderr，Finder 启动看不到 —— 加热键冲突提示时再补 UI。

### 生命周期陷阱

`_watch` / `_hotkey` / `_tray` 三个变量**必须存活到程序结束**，drop 即注销监听/热键/托盘图标。
它们故意用下划线前缀绑定而不是 `_`，不要"清理"掉。

**光靠下划线前缀不够，作用域才是关键。** `Application::run` 的 `on_finish_launching` 是 `FnOnce`，
mac 上 `did_finish_launching` 里 `callback()` 调完立刻析构（gpui-pre-macos/platform.rs:1345），
run loop 那时才刚开始。所以直接在 `.run(|cx| { let _tray = ...; })` 里绑定 = 托盘注册完马上注销，
表现为「双击没反应、菜单栏没图标、热键也不灵」，而且 stderr 一个字都没有。
现在三个句柄统一 move 进 `cx.spawn` 的常驻循环，用 `let _keep = (_watch, _hotkey, _tray);` 持有。

### 托盘菜单不能依赖弹窗开着

`MenuEvent` 的处理以前除 SHOW/QUIT 外全塞在 `if let Some(o) = &popup` 里 ——
**弹窗关着时点「清空历史」什么都不做**，表现就是点了没反应。「切换主题」「保留条数」同一个坑。
策略本来就在 `History` 里（`clear` / `set_limit`），主循环自己持有 `db` 和 `history`，直接调，
窗口开着再 `reload()` 刷界面。主题要刷 UI，窗口开着交给 `Popup::toggle_theme`，
关着时只翻库里的值，下次开窗生效。

### 托盘面板：左右键都开自绘面板

原生 `NSMenu` 只能画文字和勾选，圆角卡片 / 分段控件 / 开关都做不出来。所以
`build.rs` 里 `with_menu_on_left_click(false)` + `with_menu_on_right_click(false)`：
**左右键都开 `tray/panel.rs` 的 gpui 窗口**，原生菜单不弹（2026-12-12 起两平台统一）。
菜单与 `MenuEvent` 分派仍保留，想恢复右键兜底把开关翻回 true 即可。
`TrayIconEvent::Click` 认 `{Left|Right, Up}`，认 Down 或两者都认会一次点击开关两次。
代价：面板打不开时没有退出入口（无 Dock 图标），只能杀进程 —— 面板已两平台实机跑通，接受。

- **两页固定同高 `PANEL_H`**。切页只动内容，绝不改窗口尺寸 ——
  gpui 的 `with_animation` 闭包签名是 `(Self, f32) -> Self`，拿不到 `Window`，
  逐帧 `resize()` 做不到；高度一变底部两行就跟着上下起伏。
  代价是设置页中部有留白，这是刻意换来的「底部纹丝不动」。
- **只渲染当前页**。两页都画的话，`opacity(0)` 那页的行仍然接收鼠标事件，
  会点到看不见的条目上。淡出交给新页淡入的观感，不做交叉淡入。
- **动画元素 id 带上切页序号**（`pill-{anim_seq}` / `page-{anim_seq}`）。id 不变 gpui 会复用元素、
  动画不重跑，切页就成了瞬移；只按目标页取 id 也不行，A→B→A 第二次会复用第一次的元素。
  滑块要先画、文字后画，文字才压在滑块上面。
- **首次打开不能挂动画**（`anim_seq == 0` 时静态渲染）。动画元素第一次出现时 gpui 就会跑一遍，
  表现为「点图标开在最近页，却自己播了一段设置→最近的滑入」。切页才 `anim_seq += 1`。
- **面板要主循环代开弹窗**：`Cmd::ShowHistory` 走 mpsc 回主循环。面板自己 `show()`
  的话主循环不知道，下次热键会再开一个。
- 面板落点 `place::panel_at()`：**水平居中对齐图标中心**、顶边贴菜单栏下沿 +4，再夹进图标所在屏。
  tray 给的 `rect` 是**物理像素**，要先 `scale_for_physical()` 换算成逻辑点。
- 窗口 `WindowBackgroundAppearance::Transparent` + 内容层 `rounded(PANEL_RADIUS)`
  才有圆角卡片；`observe_window_activation` 失活即 `remove_window()`，点外面就收起。

**`rect()` 刚建好时读到 `height=0 / x=0` 是正常的** —— NSStatusItem 还没被菜单栏布局，
要等 run loop 跑起来才有真值（单屏实测 2 秒后 `{76×66 @ (1674,0)}`，scale 2 → 逻辑 38×33 @ x=837）。
别据此判断「图标没显示」。另外 macOS 26+ 菜单栏项**不再是独立窗口**，
`CGWindowListCopyWindowInfo` 枚举不到 status item，核对图标只能 `screencapture -R` 截菜单栏放大看。

**核对图标前先确认它在哪块屏上。** 多屏时 status item 未必在主屏 —— 本机双屏（副屏在上方，
`CGDisplayBounds` display 3 = `(-203,-1080,1920,1080)`、scale 1）实测 rect 是
`{38×33 @ (1039,-1082)}`：**y 是负的，数值随图标所在屏的 scale 变**（副屏 scale=1，
所以 rect 数值就等于逻辑点，不要再除 2）。在主屏 x≈837 处怎么截都是空的，不是 bug。
排查顺序：`NSScreen.screens` + `CGGetActiveDisplayList`/`CGDisplayBounds` 打印各屏 →
按 rect 的 y 判断哪块屏 → `screencapture -x -R x,y,w,h`（region 是**全局逻辑点，支持负坐标**）。
拿不准有没有画上去，用**差分**：romi 在跑截一张 → `pkill` → sleep 2 → 同区域再截 → `cmp -s`，
DIFFER 就说明确实画了东西，比在窄区域反复放大快得多。放大用 `sips -Z N`（等比缩到最长边 N），
`sips -c H W` 是居中裁剪，不能用。

**托盘点击没法自动化**（TCC 拦 `CGEventPost`，AX API 也返回 `kAXErrorAPIDisabled`）。
自验只能靠 `ROMI_PANEL=1` / `ROMI_PANEL=settings` 直接开面板并指定初始页、
`ROMI_POPUP=1` 直接开 ⌘⇧C 弹窗（热键同样送不进来），
再 `CGWindowListCopyWindowInfo` 拿窗口 id → `screencapture -o -l<id>` 精确截单个窗口
（面板窗口是普通窗口，枚举得到）。切页动画、复制、清空这些仍需人工点。

**枚举时用 `.optionOnScreenOnly`，别用 `.optionAll`**：开着窗口时会多出一个
`layer=0`、`500×500 @ (0, 屏高-500)` 的条目 —— AppKit 的离屏窗口，`.optionOnScreenOnly`
里没有它，屏幕上那块区域截出来也是桌面。按 id 截它会得到一张全白图，别当成
「启动时多开了一个白窗口」的 bug 去查。不开窗时（正常启动只挂托盘）两个筛法都是空。

### 开机自启必须用 SMAppService，不能手写 LaunchAgent

**手写 `~/Library/LaunchAgents/*.plist` 虽然能自启，但系统设置 →「登录时打开」里根本不会出现这个 App。**
那个列表只认 SMAppService / 登录项，不扫 LaunchAgents 目录 —— 用户既看不到也没法从系统里关。
所以走 `SMAppService::mainAppService()` 的 `registerAndReturnError` / `unregisterAndReturnError`，
注册后系统设置里显示成「应用程序」，和 Maccy 一样。`objc2-service-management` 已在 objc2 版本线上，
features 用默认的（只开 `SMAppService` 会缺 `objc2`/`objc2-foundation`，类型压根不导出）。

**必须从 `.app` bundle 里运行**：`cargo run` 的裸二进制没有 bundle，register 直接失败。
自验要 `cp target/release/romi Romi.app/Contents/MacOS/` → `codesign --force --deep -s -` →
从 bundle 起进程（`open Romi.app`，或带环境变量时直接执行 bundle 内那个路径）。
**`pgrep -f 'target/release/romi'` 匹配不到 bundle 里的进程**，pkill 要用 `pkill -f romi`，
否则旧实例还活着，测的其实是旧二进制。
核对：`osascript -e 'tell application "System Events" to get the name of every login item'`
应出现 Romi（这条要自动化权限，被 TCC 拦时改人工看系统设置）。
`set()` 里顺手 `launchctl unload -w` + 删掉旧版手写的 plist，否则两套自启并存、登录起两个实例。

### 从历史写回不算一次新复制

**写回后监听会收到自己造成的那次变化，必须整次跳过入库。**
照常入库会 `touch` 刷新 `last_copied_at` → 那条窜到列表最顶 → 整个列表重排，
用户按老位置点就取到别的条目（这就是「复制 PDF 粘出来只有文件名」的真凶，见上）。
`num_copies` 也会虚增：从历史取用被记成又复制了一次。

落点：`Popup` / `Panel` 写回成功后把 id 存进共享的 `Arc<Mutex<Option<i64>>>`，
主循环捕获时 `take()` 出来，交给 `app::from_history()` 判。
- **用 `is_duplicate` 比实质内容，不比 hash**：写回后系统桥接的派生表示会抖
  （utf16 时有时无），hash 对不上但其实是同一条。
- **内容对不上就照常入库**，不硬跳 —— 否则用户真实复制的新内容会被丢掉。
- `take()` 只取一次。万一写回没触发信号，标记会留到下次真实复制；那次内容若恰好相同
  就少更新一次时间，**条目已在库，不丢数据**。要精确得让 watcher 暴露 changeCount，
  clipboard-rs 给不了（已打 `ponytail:`）。
- 检查：`cargo test test_from_history`（纯逻辑）+ `cargo test test_restore_is_ours -- --ignored`
  （真写回一次再读回来，断言认得出是自己、时间与次数不变）。

### 截断文案的悬停提示

标题被 `.truncate()` 截断的行，悬停 500ms（gpui 默认延时）弹完整文案。
`ui::tip_view` 自绘一个 `Tip` 视图，**不用 `component::Tooltip`** —— 那个把内容交给富文本
`TextView` 渲染，为一条纯文本不值当，配色也不走 theme.rs 的令牌。

- **gpui 不暴露「这行截断了没」**，只能自己量：`ui::text_w()` 拿一个同样字号字重的探针 div
  调 `AnyElement::layout_as_root(AvailableSpace::min_size(), ..)` 取自然宽度，再和可用宽度比。
  短标题不挂提示，否则鼠标扫过每行都弹。可用宽度是按布局常量硬算的（行宽减左轨/图标/各段 gap/置顶），
  **改行内结构要跟着改那处算式** —— 没有读子项实际宽度的公开 API。
  为此 `row()` / `render_row()` 都多收一个 `&mut Window`（`list()` 的回调第二个参数就是它）。
- **提示里摆的是现读的原文，不是 `items.title`**：title 入库时截到了 `TITLE_MAX = 200`。
  `ui::tip_text()` 在 tooltip 的构造闭包里才读 BLOB（列表渲染仍不碰），500 字封顶加省略号。
  闭包拿不到 `&Self`，用 `cx.entity().downgrade()` + `e.read(cx).db`。
- **gpui 把 tooltip 夹在窗口内**（`prepaint_tooltip` 会按 window bounds 夹落点），
  越窗 API 在 base/component 里都是私有的。所以 `TIP_MAX_W = 280` 限宽换行，别指望长文能溢出窗口。
- **`use gpui_kit::*` 会带进 gpui 自己的 `#[test]` 属性宏**，在 ui/mod.rs 这种 glob 导入的模块里
  写普通单测会报 "recursion limit reached"。测试模块里 `use ::core::prelude::v1::test;` 盖回来。

### 日志：log 门面 + 落盘，留 7 天

**从 Finder 双击启动的实例看不到 stderr**，`eprintln!` 式排查在用户手里等于没有。
所以日志一律走 `log::info!/debug!/warn!/error!`，实现在 `utils/logger.rs`：

- 路径 `data_dir()/logs/romi-YYYY-MM-DD.log`，一天一个文件、append。
  **不放 /tmp** —— 那儿重启就清空，7 天保留没意义。
- 只留最近 7 天（含今天）：启动时 + 每次跨日切文件时清一次。
  **按文件名里的日期判断，不看 mtime**（拷贝/备份会改 mtime，据此删会误伤），
  文件名对不上 `romi-YYYY-MM-DD.log` 的一律不动。
- 默认 `Info`；`ROMI_DEBUG=1` 提到 `Debug`（此时库内部的 debug 也会进来，噪音换排查力），
  `ROMI_DEBUG=0` 显式关掉。**判定不能写成 `var_os().is_some()`** —— 那样 `=0` 也算开，
  「开日志 / 关日志」的对照实验就做不成（2026-12-22 查间歇性 bug 时要用）。
- **写不了日志也要让程序跑起来**：建目录/装 logger 失败只 eprintln，不 panic。
- **隐私红线：只记 id / kind / 格式名 / 字节数 / 条数。** 剪贴板正文、`items.title`
  （它就是内容前 200 字）、搜索词一律不进日志。隐私过滤命中只记「命中标记 + 格式名」。

**为什么用 `log` 而不是自写函数**：gpui / clipboard-rs / tray-icon / global-hotkey 内部
也走 log，装上 logger 就白捡它们的 warn/error —— 实测第一条就是
`gpui::text_system` 找不到字体的 WARN。这类问题自写函数一个字都收不到。
`log` 与 `time` 都已在 gpui 依赖树内，`time` 只开 `local-offset`（不开 macros/formatting，
少两个 proc-macro 编译单元），净新增编译单元只有一个 `num_threads`。
不用 `tracing` + `tracing-appender`：它的 non-blocking guard 一 drop 就丢尾部日志，
这个项目已经在 `_watch/_hotkey/_tray` 上踩过一次生命周期坑，不值得再加一个。

- **时区偏移必须在 `main()` 第一行取**（`utils::init_local_offset()`）：
  time crate 在多线程进程里**故意拒绝**查本地时区（返回 Err），只有还没起线程时才拿得到。
  晚一步就只能按 UTC 记，日期会在错误的时刻翻页。
- 同步写 + 一把 `Mutex<File>`。日志是低频事件（每次复制/点菜单才几行），
  多实例同时 append 可能交错整行（单次 write < 4KB 基本原子），不做文件锁。
- **失败在操作的唯一出口记，不在调用点补。** 调用点大量是 `let _ = db.xxx()` /
  `if x.is_ok()`，错误被直接丢掉，用户看到「点了没反应」而日志一个字都没有。
  `db.rs` 每个公开方法末尾挂一个 `.inspect_err(|e| log::error!("…失败: {e}"))`，
  一处覆盖全部调用者 —— 比在十几个调用点各补一遍省事，也不会漏。
  体内有多个 `?` 的（`insert` / `list` / `contents` / `trim`）实现拆成 `xxx_inner`，
  公开方法只负责挂日志，否则中途 `?` 提前 return 就漏记了。
  **「查不到」不算错误**：先 `.optional()`（rusqlite `OptionalExtension`）把
  `QueryReturnedNoRows` 变成 `Ok(None)`，再 `inspect_err` ——
  顺序反了会把 hash miss / 首次启动这些正常路径记成 error。
  `ui/popup.rs` 里 `db.contents(id)` 失败后静默 return 那条同理，已由 db 层覆盖。
- 埋点位置：启动/热键/托盘成败、捕获→入库/去重/淘汰、写回结果、隐私过滤命中、
  复制/删除/置顶/清空、上限与主题变更、自启开关成败、面板切页、窗口落点。
  `place.rs` / `theme.rs` / `store/preview.rs` 不埋 —— 纯函数且有单测，日志只是噪音。
  同一条路径不重复记（store 已记置顶/删除/清空，UI 层就不再记一遍）。

「粘贴出来只有文件名」这类问题，先看日志里 copy 的是哪条 id —— 列表里标题相同的行
极易指错，而纯文本条目（内容就是文件名那几个字）粘出来当然只有文件名。

### 设置

`settings(key, value)` 表存 `theme` 与 `limit`。**开机自启不存库** —— 真值在系统里
（mac `SMAppService.status()` / Windows HKCU Run 键），用户可能自己在系统设置里关掉，
库里存一份必然和实际对不上。`autostart::enabled()` 每次开面板现查，
`RequiresApproval`（已登记但被用户在系统里关掉）也算关。
主题启动优先级：`ROMI_THEME` 环境变量 > 库里的值 > 系统外观；环境变量只是临时覆盖，不写回库。
上限 `DEFAULT_LIMIT = 200`、`MAX_LIMIT = 500`。**上限策略整套在 `History` 里**：
`History::read_limit(&db)` 读并 clamp、`History::set_limit(&db, n)` 一步做完 clamp + 存设置 + `trim` + 重读，
`History::reload(&db)` 是唯一的「从库重读内存列表」入口（`capture`/`toggle_pin`/`remove`/`clear` 都走它）。
UI 只调这些方法再刷界面，不自己拼 `set_setting` + `trim` + `list` 三步 SQL ——
只 trim 不重读会让被淘汰的行留在界面上，这个坑封在一个地方比散在调用点安全。
`read_limit` 故意不放 `ui/`：`app.rs` 启动时也要读它，配置读取不该反向依赖 UI 层。
托盘的「保留条数」直接调 `History::set_limit`，不经过 `Popup`（弹窗可能没开）。

## 平台坑（改 clipboard.rs 前必读）

- **Windows `available_formats()` 对预定义数字格式返回 `"unknown format"`**，纯靠枚举会把文本和文件整个丢掉。
  必须显式 `has(ContentFormat::Text/Files)` 探测。
- **Windows `set_buffer` 走 `register_format`**：传 `"CF_UNICODETEXT"` 会注册一个同名自定义格式，别的应用读不到。
  内置文本走 `ClipboardContent::Text`，文件走 `Files`，其余 `CF_*` 一律跳过。
- **Windows `set_image` 会先 `empty()`**，所以图片必须放在写回 Vec 的**第一个**，后续才是 append。
  这样老程序要的 `CF_DIB` 也一并有了。
- **HTML 不能走 `ClipboardContent::Html`**：它会再包一次 CF_HTML 头，我们存的已经是带头字节，会双包头。走 `Other`。
- **mac 有大量废弃别名**（`Apple PNG pasteboard type`、`CorePasteboardFlavorType 0x...`、`dyn.*`），
  内容与正规 UTI 完全重复，写回时 macOS 还会报 "not a valid UTI string"。用精确名单 + 前缀过滤。
- **mac 的 `has(Image)` 只查 PNG/TIFF**，jpeg/heic/icns 会漏。用 `get_image().to_png()` 兜底保证有一份 PNG 给缩略图。
- **隐私过滤是自己做的**，clipboard-rs 不管：`SKIP_MARKERS` 命中就整条不入库（密码管理器的 ConcealedType 等）。
  这条不是优化，是安全边界，不要为了省事跳过。
  **2026-12-13 实测：Edge 密码本的「复制」按钮不打任何敏感标记**（走网页剪贴板 API），
  但渲染器附带 `Chromium internal source URL`（mac 名字未实测）。
  `PASSWORD_PAGE_PREFIXES` 按源 URL 认出 edge://settings/autofill/passwords、
  edge://wallet、chrome://password-manager 等页面整条跳过；`Chromium internal *`
  溯源标记本身也一律不存不写回（源 URL 泄露来源页面）。选中文字再 Ctrl+C 的密码
  没有任何标记，拦不住 —— 启发式，不是安全保证。
- mac 剪贴板没有变更通知，底层是 500ms 轮询 `changeCount`。
- **mac 写回必须让所有表示落在同一个 pasteboard item 上**。`ClipboardContent::Files` 走
  `writeObjects(NSURL)`，会另开一个只含 file-url 的 item，把一次复制拆成两条；按 item 取内容的
  应用就只看到文件名文本，粘出来是名字不是文件。所以单文件的 file-url 走 `Other`（值是
  percent-encoded 的 `file://` URL，和 Finder 给的一致），只有多文件才退回 `Files`。
  `cargo test test_files -- --ignored` 直接断言 item 数与格式数，别只看 `available_formats()` ——
  它是扁平列表，看不出 item 边界。
- **file-url 放在 item 的第一个 type**，与 Finder 原生 ⌘C 的顺序一致（file-url → utf16 → utf8）。
  `capture` 是「先探 Text 再探 Files」，入库顺序把文本排到了第一，`restore` 在 mac 把 file-url
  提到 `items[0]`（Windows 不能动，那边图片必须占第一）。`test_files_survive_restore` 断言 `types[0]`。
  **但这不是「粘出来只有文件名」的原因** —— 实测见下条，别再往这个方向查。
- **文件条目不能显式写回纯文本表示（2026-12-22 实测，这才是「粘出来只有文件名」的另一个真凶）**：
  Finder ⌘C 只写 `public.file-url` 一个 type，`public.utf8-plain-text` /
  `public.utf16-external-plain-text` 是**别人读的时候系统现桥接**出来的。
  `capture` 走扁平 `available_formats()`，会把这些派生表示当真数据一起存；
  `restore` 再显式塞回去，粘贴方一看「有现成文本」就直接取文件名，不去要文件了。
  复现：复制 jpeg → 粘出来是图片；从历史取一条文案，再从历史取那个 jpeg → 粘出来是
  「俺不中了.jpeg」几个字。探针实测：原生 NSURL 写入 `types() = [public.file-url]`，
  romi 写回是三个 type。所以 `BRIDGED_TEXT` 在 capture / restore 两端都滤掉
  （mac only；Windows 的 CF_UNICODETEXT 是真数据，不能滤）。
  `test_files_survive_restore` 断言 `types.len() == 1`。
  **判据是 `is_bridged_name`：内容 trim 后恰好等于某个 file-url 的 basename 才丢，不能一刀切。**
  从编辑器复制一段路径时剪贴板同时有 file-url 和文本正文，那种文本是用户真要粘的东西；
  一刀切滤掉后飞书里「粘不出任何东西」（2026-12-22 实测踩过）。
  capture 里的过滤要放在**枚举循环之后** —— utf16 是那一步才进来的。
  2026-12-22 飞书聊天框实测通过：Finder 复制 jpeg → 取文案 → 再取 jpeg → 粘出来是图片。
  **但这个症状是间歇的，同一天也出现过「粘不出任何东西」和「时好时坏」，那部分没定位到。**
  已排除：写回失败（日志里 `写回失败` / `没有可写的表示` 一条都没有）、
  写回后再 capture 会读坏 pasteboard（实测不会）、第三方剪贴板工具（没装）。
  抓到的异常是**写回后十几秒剪贴板整个变空**（`available_formats()` 一个格式都没有），
  且**期间 changeCount 不变、监听没报、`读到空` 的 WARN 一条都没有** ——
  所以不是别的程序 `clearContents()` 清空的（那会跳 changeCount）。
  已排除「写回的数据本身不耐久」：同一份内容从测试进程写回，
  连续采样 60 秒格式数恒定、changeCount 不动；再加上「写回后 capture 一次 + 析构
  ClipboardContext」（复刻弹窗关闭）同样 60 秒纹丝不动。autorelease pool / 上下文生命周期都不是。
  **剩下的唯一差异是 gpui 的 `window.remove_window()`**（写回紧接着就调，
  日志里每次伴随 `dispatching input for window: window not found`）。
  下一步试：把 `restore` 挪到窗口关掉之后、由主循环延迟一拍执行，看还空不空。
  `sharingd` 在跑，通用剪贴板是另一个未证实的外部干扰源。
  为此留了两条常驻日志：`app.rs` 捕获到空记 WARN（这条路径以前静默 return，查无可查）、
  `restore` 成功后记剪贴板**实际**格式名（不是我们打算写的那几份）。再碰到先看这两行。
- **Finder ⌘C 图片文件时附带的不是图标，是真正的图片内容**（2026-12-22 实测）：
  复制 `俺不中了.jpeg` 后剪贴板里有 `JPEG picture 39065`（≈ 文件本身 38943 字节）、
  `PNGf 70406`、`TIFF picture 4198008`、`icns`、`AVIF`、`8BPS` 等十几份。
  复制 PDF 时同样有 TIFF/PNG，但那是**首页渲染预览**（4MB TIFF 与 2MB PDF 毫无关系）。
  现在 `capture`/`restore` 对文件条目一律丢掉 IMAGE_FORMATS，所以写回后这些都没有 ——
  粘贴方要图只能自己去读 file-url。**这是「第一步 Finder 复制能粘出图、从历史取就不行」
  最可能的机制，但没验证，别当结论。** 要改就按「文件本身是不是图片」分开处理：
  图片文件保留图片表示，PDF 之类继续丢。别一刀切放开，那会把 PDF 粘成预览图。
- **「粘出来只有文件名」实测过的等价性（飞书 = Chromium 131 内核）**：
  真实路径 percent-encoded URL 与 Finder 的 `file:///.file/id=6571367.5774199` 形式、
  带不带 `public.utf16-external-plain-text`、带不带文件图标，**粘出来全是文件，没有差别**。
  `readObjects(NSURL)` / `NSFilenamesPboardType` 桥接 / AppleScript `clipboard info` /
  `the clipboard as «class furl»` 四条读法也都等价。utf16 是系统自动桥接的，item 里没有也会出现。
  另一个原因是**列表在点击那一刻重排了，用户按老位置点到了另一条**（见上一条才是内容层面的真凶）。
  2026-12-11 用日志实测确认：`17:36:53 复制 id=33 下标=3` → 入库 touch → 重排 →
  `17:37:00 复制 id=86 下标=3`。同一个「第 3 行」两次取到不同条目，
  想复制的那条一次都没取到。见下「从历史写回不算一次新复制」。
  另一个次要原因：列表里有纯文本条目，内容恰好就是文件名那几个字（kind 不同，
  永远不会与文件条目合并），指错行复制的就是它。见 store.rs 的 `is_duplicate`。
- **去重不能只靠全量 hash**：同一个文件复制两次，Finder 附带的派生表示会抖（utf16 时有时无、
  图标延迟提供），`hash_of` 就变，同一个 PDF 在列表里堆成好几行。`History::capture` 在 hash miss
  后按 kind+title 筛候选，再用 `is_duplicate` 比实质内容（文件比路径集合 / 图片比 PNG / 文本比文本）。
  纯文本的「a.pdf」与文件条目 kind 不同，永远不会合并 —— 合并了就等于把文件粘成文件名。
- **`com.apple.finder.noderef` 不存也不写回**：`dataForType` 只能读到 1 字节占位（Finder 延迟提供），
  存下来写回等于塞一份残缺的节点引用。Finder 自己 ⌘C 时压根不写这个类型。
- **Finder 的 file-url 可能是 `file:///.file/id=6571367.5774199` 形式**（file id URL，不是真实路径）。
  `clipboard-rs` 的 `get_files` 走 `NSURL.path()`，系统会解析成真实路径，所以入库拿到的是好路径；
  但别自己按字符串剥 `file://` 前缀 —— 那样得到的是 `/.file/id=...`。
- **复制文件时 Finder 会附带文件图标的图片表示**（`com.apple.icns` + 一份 4MB `public.tiff`）。
  存下来写回，粘贴方就把它当图片贴 —— 复制 PDF 粘出来是一张预览图而不是文件。
  所以 `capture` 里「有文件格式就跳过所有 IMAGE_FORMATS，也不做 PNG 兜底」，
  `restore` 里同样滤一遍（库里 2026-12-10 之前入库的旧条目还带着图标）。
  图标是可再生的派生数据，应用按路径自己取，丢掉不影响保真。
- **gpui 默认在「最后一次输入是键盘」时把 hover 判成 false**（`Hitbox::is_hovered`）。
  弹窗焦点常驻搜索框，打完字鼠标扫列表就没有悬停反馈。行上要设
  `hover_listener_mode(HoverListenerMode::InputModalityIndependent)`。
  另外 hover 的 leave 只在离开的是当前悬停行时才清 `hovered`，否则跨行移动会把新行的悬停抹掉。
- **mac 上 `PlatformDisplay::bounds()` 的 origin 恒为 0，`visible_bounds()` 是屏内相对坐标**
  （gpui-pre-macos/display.rs:114），多屏会叠成一团。要全局坐标必须自己调 `CGDisplayBounds`，
  再按 `DisplayId` 匹配 gpui 的屏只取内缩量。`place::screens()` 就是这么做的。
- mac 全局鼠标用 `CGEvent::new(src).location()`（Quartz 坐标，左上原点、逻辑点，和 gpui 一致）。
  **别用 `NSEvent::mouseLocation()`**，它是左下原点，要翻转，容易错。

## 文件访问权限：双击启动粘不出文件（2026-12-22 实测定案）

**同一个 jpeg，放 `~/Desktop` 粘不出东西，放 `/Users/Shared` 就正常。** 这是判据。

macOS 只在**写入方自己有权访问那个文件**时，才给 pasteboard 附沙箱扩展授权令牌。
双击 / 开机自启（LaunchServices）起来的 Romi 是独立 TCC 身份，没有桌面/文稿/下载文件夹的权限；
`cargo run` 或直接执行 bundle 内二进制则**继承终端的权限**，所以「终端好、双击坏」。
日志里 `sandbox_extension_consume failed: 1 (Operation not permitted)` 就是令牌消费失败。
**自验一定要用 `open Romi.app`（或双击），别用直接执行二进制** —— 后者会把这个问题整个掩盖掉。

两处缺一不可：
1. `packaging/Info.plist` 的 `NSDesktopFolderUsageDescription` / `NSDocumentsFolderUsageDescription`
   / `NSDownloadsFolderUsageDescription` / `NSRemovableVolumesUsageDescription`
   / `NSNetworkVolumesUsageDescription`。**没有这些 key，系统授权框根本弹不出来。**
2. 权限本身：`restore_mac()` 在 `clearContents` **之前**对每个路径 `File::open` 一次。
   **TCC 没有查询权限的 API，唯一触发方式是真去访问一次** —— 从没问过就弹系统授权框，
   已允许无感通过，已拒绝不会再弹（只记 warn 指向系统设置）。
   `File::open` 只拿句柄不读内容，大文件也不费；放在清剪贴板之前，免得答框期间剪贴板是空的。
   2026-12-22 实测通过：桌面 PDF → 取文案 → 再取 PDF → 弹授权框 → 允许 → 粘出 PDF。
   **天花板**：只有桌面/文稿/下载/外置卷/网络卷这五类会弹框，别的路径 TCC 不管或另有规则；
   而且**授权对已运行进程不生效**，系统会要求重启 app。要覆盖全部路径仍需用户在
   系统设置 → 隐私与安全性 →「完全磁盘访问权限」里打开 Romi。弹框只是免掉一上来就翻设置。
   **非保护路径（`/tmp` / `~/Library/Caches` / `/Users/Shared` / 代码目录）不需要任何授权**，
   2026-12-22 实测 `/tmp` 下的文件复制粘贴正常。用户-facing 的原因与操作步骤写在
   README.md / README.zh-CN.md 的「macOS：粘贴文件需要文件夹权限」一节，改权限逻辑要同步那两处。

写回本身也有个坑：`clipboard-rs` 的 `Other("public.file-url", bytes)` 走 `setData:forType:`，
**只塞裸字节、不附令牌**，即使有权限粘贴方也打不开。所以 mac 的文件写回走自己的
`restore_mac()` → `writeObjects:[NSURL]`，由 AppKit 附令牌，和 Finder ⌘C 同一条路。
一个文件一个 pasteboard item，多文件天然就对。

排查这类问题的手段（都实测有效）：
- `cargo test test_pb_state -- --ignored --nocapture` 读 changeCount + 格式 + item 数。
  **changeCount 不变而格式变空 = 没人清空，是权限/可见性问题**，别再往「谁清了剪贴板」查。
- `log show --predicate 'process == "pboard"' --info --debug` 能看到哪个 pid 在动剪贴板。
  Romi  coalition 里的 `SafariPlatformSupport.Helper` 会反复 `pboard.create`，是噪音不是元凶。
- 写回后十几秒才变空，且**粘贴失败时才空、成功时不空** —— 变空是结果不是原因。
- `cargo test test_multi_file_items -- --ignored` 断言每个文件一个 item、item 里只有 file-url。

## 图标生成坑（改 packaging/mkicon.swift 前必读）

- **抠背景时 RGB 必须和 alpha 一起归零**。上下文是 `premultipliedLast`，只置 `alpha=0`
  留下 RGB>alpha 的非法预乘数据，`CGContext.draw` 缩放时把整张图当不透明处理，白底原样回来。
  表现是「四角必须透明」怎么改都不生效，而肉眼看 PNG 又只是「蓝色方块没问题」。
- **抠背景判据是「非蓝」不是「近白」**：原图右下角有米色投影，`RGB>235` 漏掉它，
  残留的不透明块还会把洪水填充挡在外面。仍然只清与边缘连通的像素，全局阈值会打穿白色字形。
- **`CGContext(data: &局部数组).makeImage()` 不复制像素**，函数返回后缓冲失效。
  用 `CGDataProvider(data: Data(b) as CFData)` 构造 `CGImage`，由 provider 持有。
- **验证透明的读回上下文必须 `setBlendMode(.copy)`**：默认 src-over 跳过全透明源像素，
  哨兵缓冲原样不动，读回的值分不清「真透明」还是「压根没画」。脚本里的四角 `precondition` 靠这个才可信。
- **主体要占画布 ~80%**（macOS 图标网格）。原图主体只占 53%，不裁白边直接缩到 1024 就是「图标一圈空白」。
  脚本按主体包围盒外扩 `side/8` 裁剪。

## gpui-kit API 实测差异

`gpui_kit::*` 就是 gpui 的门面（gpui-pre + base + component + assets）。开 `component` feature 只为了 `Input`——
gpui 核心没有文本输入控件，自己写要连中文 IME 一起实现。

- `open_window()` 返回 `Task<Result<..>>` 不是 `Result`，用 `.detach_and_log_err(cx)`，不能 `.expect()`。
- 从 `entity.update()` 里返回元素时，`impl IntoElement` 会撞生命周期，函数签名要写 `AnyElement`。
- `Icon::with_size` 需要 `use gpui_kit::component::Sizable as _;`。
- 缩略图用 `ImageSource::Image(Arc::new(Image{format, bytes, id}))`，gpui 自带解码缓存；
  `RenderImage::new` 收的是 `SmallVec<[image::Frame;1]>`，不是裸字节。
- 输入框的亮暗要单独设 `component::Theme::global_mut(cx).mode`，否则深色列表配白底输入框。
- 文本省略号用原生 `.truncate()`，但**从行到文本的每一层 flex 容器都要 `.min_w_0()`**，
  少一层子项就按内容宽度撑开、截断永不触发（gpui 的 truncate 需要一个 Definite 宽度）。
- `Theme` 不能做 `const`（Hsla 转换非 const），配色存 `[u32; 8]` 常量数组、`theme::of()` 运行时构造。
- **搜索框会抢走列表的快捷键**。gpui-base 的输入引擎在 `"Input"` context 里绑了
  `cmd-backspace = DeleteToBeginningOfLine`（`input/base/state.rs:182`），而 action 从焦点节点往外派发，
  焦点常驻搜索框 → 我们 `"Romi"` context 的 `cmd-backspace = Delete` 永远轮不到。
  ⏎ 能用是因为输入框把它转成 `InputEvent::PressEnter` 让我们订阅，⌘⌫ 没有这种转发。
  **`capture_key_down` 也不行**：mac 上 Cmd 组合走 `performKeyEquivalent`，被输入框的 keymap
  直接消费成 action，`KeyDownEvent` 根本不派发（实测日志里连普通 ⌘ 组合的 keydown 都没有）。
  唯一可靠的落点是 `cx.intercept_keystrokes` —— 它跑在 action 派发**之前**，
  `cx.stop_propagation()` 能挡住输入框把 ⌘⌫ 执行成 `DeleteToBeginningOfLine`（清空搜索词）。
  **挡和删必须在同一个 interceptor 里做完**：被 interceptor 消费的按键不会再进
  `observe_keystrokes`（gpui-pre app.rs:2966 明说，window.rs:7045 消费后直接 return）——
  「interceptor 只挡、observer 负责删」的分工等于把删除也一起挡掉了，实测就是不响应。
  interceptor 是 App 级的，拿不到 `&mut Popup`，用 `cx.entity().downgrade()` + `entity.update()` 回调。
  `observe_keystrokes` 仍然有用：它在 action 之后运行，`e.action` 能看到最终匹配到的是谁
  （实测 `Some("input::DeleteToBeginningOfLine")`），排查这类问题用它看落点。
  删除只留这一条路径，别再同时绑 `cmd-backspace`，否则会删两条。
  排查这类问题：`ROMI_DEBUG_KEYS` 式的临时 eprintln + 从终端起二进制看 stderr，
  比推理 AppKit 事件链快得多。
- **Windows 的 Ctrl 映射到 `modifiers.control`，`modifiers.platform` 是 Win 键**。
  只绑 `cmd-*` 的快捷键在 Windows 上一律不触发，删除键这类要额外绑 `ctrl-*`。

## 验证约定

- 非平凡逻辑留一个可运行检查；故意简化的地方打 `ponytail:` 注释，写明天花板与升级路径。
- `cargo test test_prune_keeps_7_days` / `test_day_name_roundtrip` 覆盖日志的保留与文件名解析。
- **mac 上合成键盘事件（`CGEventPost` / `postToPid`）送不进这个进程**，连普通字符都进不了搜索框。
  键盘 action 与托盘点击没法自动化验证，只能靠单元测试直接调函数 + 人工按键确认。
- 截图验证：Swift 取 `CGWindowID` 后 `screencapture -o -l<id> out.png`。
- **Windows 侧全部行为尚未实机验证。** 改 Windows 分支时如实说明这一点，不要声称已验证。
