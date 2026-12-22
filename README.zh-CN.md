# Romi

<p align="center">
  <img src="icon/Romi.png" width="128" alt="Romi">
</p>

<p align="center"><b>复制一次，随时找回。</b></p>

<p align="center">macOS 与 Windows 的剪贴板历史工具，常驻菜单栏 / 托盘 · Rust + gpui</p>

<p align="center"><b>简体中文</b> · <a href="README.md">English</a></p>

---

Romi 把复制过的东西留在本地，`⌘⇧C` 在鼠标位置唤起列表，点一条即写回系统剪贴板。
原生格式原样存、原样写回 —— 带格式的文本、图片、Finder 里的文件，粘出来还是原来的东西。

**macOS（菜单栏）与 Windows（系统托盘）** 各一个原生二进制：不占 Dock、没有后台服务要管，
常驻空闲约 30 MB 内存，数据全在一个本地 SQLite 文件里。

## 特性

- **富文本保真** —— 存平台原生格式名 + 原始字节，写回时原样塞回，**绝不转换**。
  从 Word / 飞书 / 浏览器复制的带格式文本、图片、Finder 里的文件，粘出来还是原来的东西，
  不是降级成纯文本或只剩文件名。
- **三种条目**：文本 / 图片 / 文件。图片行带缩略图，文件行比的是路径集合而不是文件名文本。
- **敏感内容不记录** —— 从密码管理器、浏览器密码页复制的密码等敏感内容自动跳过，
  不会进入历史，也不会落盘。
- **置顶** —— 常用条目钉住，不占保留额度，清空历史也保留。
- **搜索** —— 大小写不敏感，匹配条目标题（入库时取内容前 200 字）。
- **深色 / 亮色** —— 跟随系统，也可手动切换；强调色是暖琥珀，只用在选中行左轨、置顶图标、⏎ 键帽，占屏 <3%。
- **中英双语** —— 界面默认跟随系统语言：中文系统显示中文，其余系统语言一律显示英文；也可在面板「设置」页手动切换。
- **保留条数可选** 100 / 200 / 300 / 500，默认 200。
- **开机自启** —— 在设置里一键开启，登录系统后自动常驻；随时可在系统设置里查看或关闭。
- **不占 Dock** —— mac 只在菜单栏出现（`LSUIElement` + `Accessory` 激活策略）。
- **占用小** —— 菜单栏常驻实测物理内存 **28 MB**，峰值 106 MB（`vmmap` physical footprint，
  Apple Silicon / macOS 27）。列表渲染只读 title / kind，只有选中条目和悬停提示才读 BLOB。
- **本地优先** —— 没有账号、没有网络请求、没有遥测。数据全在一个 SQLite 文件里。

## 界面预览

| 历史弹窗（⌘⇧C） | 托盘面板 · 最近 | 托盘面板 · 设置 |
|:---:|:---:|:---:|
| ![历史弹窗](imgs/popup.png) | ![托盘面板最近页](imgs/panel-recent.png) | ![托盘面板设置页](imgs/panel-settings.png) |

## 安装

下载 **[Releases](https://github.com/hopper997/romi/releases/latest)** 里对应平台的包：

| 平台 | 文件 |
|---|---|
| macOS（Apple Silicon） | `Romi-vX.Y.Z-macOS-arm64.zip` |
| Windows x64 | `romi-vX.Y.Z-windows-x64.exe` |

推 `v*` tag 时 CI 自动建 Release 并附上这两个包。想取某次构建的中间产物，
去 [Actions](https://github.com/hopper997/romi/actions) 对应 run 的 Artifacts
（`romi-macos-arm64` / `romi-windows-x64`）。

### macOS：首次打开要手动放行

CI 出的 `.app` 只有 **ad-hoc 签名，没有公证（notarization）**，Gatekeeper 会拦。
放行一次即可：

1. 解压后把 `Romi.app` 拖进「应用程序」，双击一次（会被拦下）。
2. 打开 **系统设置 → 隐私与安全性**，往下找到「已阻止 Romi…」，点 **仍要打开**。
3. 或者一条命令去掉隔离标记：
   ```bash
   xattr -dr com.apple.quarantine /Applications/Romi.app
   ```

**macOS 15 起「右键 → 打开」已经不能再绕过 Gatekeeper**，只能走上面两条路。

### macOS：粘贴文件需要文件夹权限

Romi 取用文件条目时需要对应文件夹的访问权限，**否则粘出来是空的**。
桌面 / 文稿 / 下载 / 外置卷 / 网络卷首次取用会弹系统授权框，点「允许」即可。

剪贴板历史里什么路径都可能有，逐个授权覆盖不全，**建议直接给完全磁盘访问权限**：

1. **系统设置 → 隐私与安全性 → 完全磁盘访问权限**
2. 点 **`+`** 选中 `Romi.app`，把开关打开
3. **退出 Romi 再重新打开** —— 授权对已经在跑的进程不生效

### Windows：SmartScreen 提示

未签名的 exe 会弹「Windows 已保护你的电脑」：点 **更多信息 → 仍要运行**。签名申请中，见[签名](#签名)。

## 使用

| 操作 | macOS | Windows |
|---|---|---|
| 唤起历史列表（在鼠标位置） | `⌘⇧C` | `Ctrl+Shift+C` |
| 复制选中条目 | `⏎` 或直接点 | `⏎` 或直接点 |
| 置顶 / 取消置顶 | `⌘P` | `Ctrl+P` |
| 删除条目 | `⌘⌫` | `Ctrl+Del`（`Ctrl+⌫` 也认） |
| 切换深色 / 亮色 | `⌘⇧L` | `Ctrl+Shift+L` |
| 收起 | `Esc` 或点窗口外 | `Esc` 或点窗口外 |

**选中由鼠标悬停决定，没有键盘游标** —— 鼠标指哪条，`⏎` / `⌘P` / `⌘⌫` 就作用在哪条。
鼠标移到搜索框后，选中会留在最后指过的那条。

标题被截断的行，悬停 500ms 弹出完整文案（最多 500 字）。

**托盘图标**：左右键都开自绘面板（「最近」5 条 + 「设置」两页），再点一次收起。
清空历史 / 切换主题 / 保留条数 / 界面语言 / 退出都在面板里。
界面语言默认跟随系统（中文系统 → 中文，其余 → 英文），在「设置」页的「语言」一栏可随时切成中文或 English，选择立即生效并记住。

## 隐私与数据

| 内容 | macOS | Windows |
|---|---|---|
| 数据库 | `~/Library/Application Support/romi/romi.sqlite` | `%APPDATA%\romi\romi.sqlite` |
| 日志 | 同目录 `logs/romi-YYYY-MM-DD.log` | 同左 |

- 一条历史 = `items` 一行（title / kind / 时间 / 次数）+ `contents` 多行（每种表示一行 BLOB）。
- 单种表示超过 **32MB** 不入库。
- 日志一天一个文件，只留最近 7 天。**只记 id / kind / 格式名 / 字节数 / 条数** ——
  剪贴板正文、条目标题、搜索词一律不进日志。隐私过滤命中只记「命中标记 + 格式名」。
- 默认 `Info` 级；`ROMI_DEBUG=1` 提到 `Debug`。
- 从历史写回**不算一次新复制**：不刷新时间、不虚增复制次数、不重排列表。
- 开机自启的状态**不存库**，每次现查系统（用户可能自己在系统设置里关掉）。

## 从源码构建

```bash
cargo build --release
cargo test          # 纯逻辑单测，不碰真实剪贴板 / GUI
```

macOS 组装 `.app`、Windows 的构建限制、图标资源的生成，全在 **[packaging/README.md](packaging/README.md)**。
Windows **不能在 mac 上交叉编译**（gpui 的 release 构建要 Windows SDK 的 `fxc.exe`），走 CI 或 Windows 机器。

几个自验入口（合成键盘事件在 mac 上送不进本进程，热键和托盘点击没法自动化）：

```bash
ROMI_DEBUG=1 ROMI_PANEL=1 cargo run          # 启动直接开托盘面板
ROMI_DEBUG=1 ROMI_PANEL=settings cargo run   # 直接开在「设置」页
ROMI_DEBUG=1 ROMI_POPUP=1 cargo run          # 启动直接开历史弹窗
ROMI_THEME=dark cargo run                    # 临时覆盖主题，不写回数据库
```

## 签名

- **macOS**：暂未签名，首次打开要按[安装](#安装)里的步骤放行一次。
- **Windows**：免费开源签名（SignPath Foundation）申请中，批下来之前会有 SmartScreen 提示，
  点「更多信息 → 仍要运行」即可。

## 许可证

MIT，见 [LICENSE](LICENSE)。

## 架构

```
clipboard::capture()  →  Vec<(format, bytes)>   ← 平台差异全部止步于此
store::preview()      →  Preview::{Text,Image,Files} → kind() / title() 派生列
store::History        →  hash 去重 / touch / insert / trim / 内存列表
db::{items,contents}  →  一条历史 = 一行 items + 多行 contents（每种表示一行 BLOB）
ui::Popup             →  只读 title/kind 画列表，选中时才读 BLOB
```

核心不变量：**存平台原生格式名 + 原始字节，写回时原样塞回，绝不转换。**
`store` / `ui` 看到的统一是 `(format, bytes)`，不认识任何平台概念；
所有平台特例都落在 `clipboard.rs` 一个文件里，不外溢。

分层细节、平台坑、gpui API 实测差异见 **[CLAUDE.md](CLAUDE.md)**（中文，也是给 AI 协作者的上下文）。

## 灵感

Romi 的交互范式借鉴了 [Maccy](https://maccy.app)([p0deje/Maccy](https://github.com/p0deje/Maccy))
