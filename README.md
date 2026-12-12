# Rove

Rove 是一款以工作区、侧栏标签和分屏组织浏览的桌面浏览器。Windows 10/11 版使用 WebView2，Linux 版使用 WebKitGTK。界面与部分交互参考并移植自 Zigzag，当前正式版本为 **0.1.5**。

[下载发行版](https://github.com/haitang000/RoveBrowser/releases/latest) · [0.1.5 更新说明](docs/releases/0.1.5.md) · [反馈问题](https://github.com/haitang000/RoveBrowser/issues) · [验证记录](docs/VALIDATION.md)

## 功能概览

- **工作区和标签**：按工作区组织标签、固定标签和分屏；顶部常用网站跨工作区共享，最多 8 个。支持拖动排序、移动标签和悬停预览。后台标签在一段时间未查看后休眠以节省内存，再次打开时回到原来的位置；可在设置中关闭。侧栏会为后台播放声音的标签显示 Now Playing 卡片，可播放/暂停、静音，或隐藏当前页面的卡片。拖动侧栏右边缘可调整宽度，重启后保留；双击边缘恢复默认宽度。
- **浏览与分屏**：导航、历史、下载、页面查找，以及两个独立网页并排浏览。Shift 点击链接可使用 Peek 临时预览，再将其转为普通标签。
- **阅读模式**：文章页面的地址栏显示阅读按钮，也可按 `Ctrl+Alt+R` 打开。提取正文并保留图片、代码、表格；右上角 Aa 调整字体、字号、栏宽和自动／浅色／纸色／深色主题，偏好随会话保存。`Esc` 退出并回到原网页的位置；阅读期间的查找和字号快捷键作用于正文。
- **命令面板和设置**：通过命令面板搜索地址、标签及历史；设置页提供搜索引擎、外观、下载目录、快捷键和浏览数据管理等选项。
- **新标签页和 Widget**：按时段问候、历史与收藏推荐，以及可添加、移除、拖动排序和调宽的时钟、GitHub 贡献图、日历、便签。点击 Widgets 旁的 Edit 进入 Discover，Done 完成编辑；称呼、布局和便签随会话保存。GitHub 贡献图仅查询填写的用户名的公开记录，由 [GitHub Contributions API](https://github.com/grubersjoe/github-contributions-api) 提供，需要联网；其他组件可离线使用。
- **首次引导和导入**：可从 Edge、Chrome、Firefox、Brave、Vivaldi、Opera 的配置导入书签和历史，并从 CSV 导入密码。导入的密码使用 Windows DPAPI 加密，并需用户手动选择填充。
- **会话恢复**：工作区、标签和历史保存在 SQLite；网站登录等站点状态由 WebView2 管理。支持通过 Windows 设置将 Rove 设为 HTTP/HTTPS 链接的默认浏览器。

在「设置 → 通用 → 标签页」可选择新标签出现在列表底部（默认）或当前标签下方。右键点击网页标签可设置「此网站保持唤醒」：只按当前域名记住，不影响其他网站的自动休眠。也可以选择「生成网页二维码」用手机继续浏览；二维码在本地生成。

在「设置 → 实验性」可开启下载自动归类，默认关闭。开启后，常见文件按扩展名保存至下载目录下的 Images、Documents、Archives、Audio 或 Videos 子文件夹；未匹配的文件和手动指定的保存位置不变。

点击侧栏底部的「新建」可创建 Space、分屏或标签页。创建 Space 时可先填写名称、选择图标与主题，确认后自动切换；取消会回到原来的网页。

点击侧栏「固定标签」旁的 `+` 可创建文件夹。拖动标签可以归类或排序，也可以通过标签右键菜单移入、移出文件夹。文件夹顺序和折叠状态随工作区保存，解散文件夹会把标签放回固定区。

默认快捷键包括 `Ctrl+L`、`Ctrl+T`、`Ctrl+W`、`Ctrl+Shift+T`、`Ctrl+Tab`、`Ctrl+B`、`Ctrl+R`、`Alt+←/→` 和 `Ctrl+,`；`Ctrl+1` 至 `Ctrl+9` 切换工作区，`Ctrl+Shift+F` 切换侧栏完整展开。快捷键可在设置中修改。可在「设置 → 实验性」开启「工作区数字提示」；启用后按住 `Ctrl` 显示工作区编号，默认关闭。

## 安装与使用

Linux x64 Canary 便携包可从 [GitHub Canary 发布页](https://github.com/haitang000/RoveBrowser/releases/tag/canary) 下载。GitHub Actions 的 `rove-linux-x64` 产物和 GitLab CI 的 `linux-package` 作业也提供 `Rove-<版本>-linux-x64.tar.gz` 与配套 SHA-256 校验文件。也可[从源码构建](#linux-构建与运行)。

Linux 便携包以 Debian 12（glibc 2.36）为构建基线，运行需要 GTK 3 和 WebKitGTK 4.1（引擎版本 2.40 或更新）。安装系统运行库后，在下载目录用 `sha256sum -c Rove-<版本>-linux-x64.tar.gz.sha256` 校验压缩包，再解压并运行目录内的 `./rove`。WebKitGTK 运行库在 Debian / Ubuntu 上为 `libwebkit2gtk-4.1-0`，在 Fedora 上为 `webkit2gtk4.1`，在 Arch Linux 上为 `webkit2gtk-4.1`。

从 [GitHub Releases](https://github.com/haitang000/RoveBrowser/releases) 下载 Windows x64 安装程序（`*-setup.exe`）或便携 ZIP。需要 Windows 10/11 x64，或能够运行 x64 应用的 Windows ARM64，以及 Microsoft Edge WebView2 Evergreen Runtime。

- **安装版**：运行安装程序，默认安装到 `%LOCALAPPDATA%\Programs\Rove`，无需管理员权限。已有 WebView2 Runtime 时可离线安装；缺少时安装程序会联网调用微软引导程序。安装包目前未签名。
- **便携版**：解压 ZIP，运行 `Rove.exe`。需要预先安装 WebView2 Runtime。运行发行版无需 Node.js 或 Rust。

卸载或覆盖升级会保留用户数据。Rove 沿用旧版 EraBrowser 的用户数据目录、数据库和内部协议，以保留已有会话与登录状态；便携版默认也使用同一目录，并非将资料保存在程序文件夹中。测试时可通过 `ERA_DATA_DIR` 指定独立目录。

在「设置 → 关于 Rove」选择通道并点击「检查更新」。Preview 跟随 GitHub 上带版本号的正式发布和预发布。Canary 跟随 GitHub `main` 分支 push 后成功打包的构建。发布流程会更新 `update-feed` 分支的静态清单，应用直接读取该文件。

检查到 GitHub 有新版时，Rove 会自动下载并校验更新包；确认后才保存当前会话、安装和重启。在「关于 Rove」可分别为 Preview 和 Canary 选择 GitHub、Google Drive 或 GitLab 作为更新包的下载来源。版本仍通过官方更新清单检查；镜像没同步时不会改下其他来源。GitLab Canary 只接受同一提交且标记正确的构建。Google Drive 镜像发布后也可以打开外链手动下载。

在「设置 → 通用 → 设为默认浏览器」或首次引导最后一步打开 Windows 默认应用设置，再由用户选择 Rove。便携版移动位置后，可再次点击该按钮更新注册路径。当前仅注册 HTTP/HTTPS 链接，不关联本地 HTML 或 PDF；详情见 [默认浏览器支持](docs/DEFAULT_BROWSER.md)。

在「设置 → 扩展」点击「加载本地扩展」，选择包含 `manifest.json` 的 Manifest V3 扩展目录并确认权限。Rove 保存独立副本，扩展会作用于所有工作区的匹配网页。可以随时停用或卸载；手动更新时，卸载后再加载新版本。

在 Rove 打开 Chrome 网上应用店的扩展详情页，点击「添加到 Rove」，在当前页面的弹窗中查看权限并确认安装。也可从浏览器菜单安装当前商店扩展，或在「设置 → 扩展」粘贴详情链接或扩展 ID。「设置 → 扩展」会显示已安装扩展的图标。Rove 验证 CRX3 安装包的商店签名和开发者签名，并保留官方扩展 ID。

点击地址栏旁的扩展按钮，然后选择已启用的扩展，即可在浮窗打开它声明的弹窗页面或选项页。

## 开发

### 环境要求

- Windows 10/11、Microsoft Edge WebView2 Evergreen Runtime
- Node.js 22.12 或更新版本（发行工作流使用 Node.js 22）
- Rust stable 的 Windows MSVC 工具链、Visual Studio Build Tools 的 C++ 桌面开发组件和 Windows SDK
- 构建安装程序另需 [Inno Setup 6](https://jrsoftware.org/isinfo.php)

在仓库根目录的 PowerShell 中运行：

```powershell
npm ci
npm run native:dev
```

`native:dev` 先构建前端，再将 `dist` 嵌入原生程序并启动；修改前端后需重新运行。为避免使用日常资料，可在启动前设置独立目录，例如：

```powershell
$env:ERA_DATA_DIR = Join-Path (Get-Location) '.local\dev-profile'
npm run native:dev
# 恢复默认目录：Remove-Item Env:ERA_DATA_DIR
```

仅预览界面时可运行 `npm run dev`，并打开终端显示的地址。该模式不是真正的浏览器宿主，不能用于验证外部网页和 Windows 原生功能。

### Linux 构建与运行

需要 Node.js 22.12 或更新版本、Rust stable、GTK 3 和 WebKitGTK 4.1（引擎版本 2.40 或更新），可在 X11 或 Wayland 桌面运行。先安装发行版的构建依赖。

| 发行版 | 命令 |
| --- | --- |
| Debian / Ubuntu | `sudo apt install build-essential pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev` |
| Fedora | `sudo dnf install gcc gcc-c++ make pkgconf-pkg-config gtk3-devel webkit2gtk4.1-devel` |
| Arch Linux | `sudo pacman -S --needed base-devel pkgconf gtk3 webkit2gtk-4.1` |

依赖包可在发行版仓库查看。[Debian](https://packages.debian.org/bookworm/libwebkit2gtk-4.1-dev) · [Fedora](https://packages.fedoraproject.org/pkgs/webkitgtk/webkit2gtk4.1-devel/) · [Arch Linux](https://archlinux.org/packages/extra/x86_64/webkit2gtk-4.1/)

在仓库根目录运行：

```sh
npm ci
npm run native:dev
# 或构建 Release 并直接运行二进制
npm run native:build
./native/target/release/rove
```

Linux 支持 HTTP/HTTPS 浏览、标签和工作区、分屏、网页查找、缩放、下载、历史和会话恢复。默认资料位于 `${XDG_DATA_HOME:-$HOME/.local/share}/erabrowser`，可通过 `ERA_DATA_DIR` 指定独立目录。网站登录状态由同一资料目录下的 WebKitGTK 管理。

官方 GitHub Linux x64 Canary 便携包支持在 **设置 → 关于 Rove** 检查更新、自动下载并校验；确认后才保存会话、替换程序并重启。保留解压目录中的隐藏安装标记，并确保当前用户能写入该目录。Linux 仅接入 GitHub Canary；旧版本需先手动升级一次。设置内更新不需要安装 `curl` 或 `tar`，也不运行提权命令。

扩展、阅读模式与朗读、浏览器数据导入、系统默认浏览器注册和 Agent/Codex 集成暂限 Windows。Linux 上网站的摄像头、麦克风、定位和通知请求会被拒绝。

原生宿主提供默认关闭的 [Agent 标签接口](docs/AGENT_TABS.md)，支持隔离的后台标签页、普通标签页管理、网页读取、表单填写、页面键盘和指针，以及 iframe 操作。

Chrome DevTools MCP 默认关闭，可在「设置 → 实验性」启用并重启 Rove。启用后，MCP 客户端可以读取网页标签的页面快照、截图、控制台和网络记录。 [接口配置](docs/CHROME_DEVTOOLS_MCP.md)

可以从浏览器菜单将当前标签页共享给 Codex，用于读取网页、点击、填写和滚动。 [Codex 接入说明](docs/CODEX.md)

### 构建与打包

```powershell
npm run native:build  # 前端 + 原生 Release；输出 native\target\release\rove.exe
.\scripts\package.ps1 # 将上述构建打成 release 下的便携 ZIP
npm run installer     # 构建 x64 Release 和安装程序，输出到 release
```

安装器脚本会下载并校验微软 WebView2 引导程序。若 Inno Setup 编译器不在默认位置，可设置 `$env:INNO_SETUP_COMPILER` 为 `ISCC.exe` 的路径。已有同一源码的安装器构建产物时，可用 `npm run installer -- -SkipBuild` 重新打包。发行工作流同时生成安装 EXE 和便携 ZIP。

在 Linux x64 上，先运行 `npm ci` 和 `npm run build`，再运行 `bash scripts/package-linux.sh`，即可在 `release/` 下生成与 CI 格式相同的便携包和校验文件。

### 测试

```powershell
npm run build                           # TypeScript 检查和前端构建
npm test                                # 前端单元测试
npm run test:e2e                        # 界面测试，使用本机 Microsoft Edge
cargo test --manifest-path native/Cargo.toml -- --test-threads=1
cargo build --manifest-path native/Cargo.toml
npm run test:native                     # Windows 原生宿主 / WebView2 冒烟测试
npm run test:native:devtools-mcp        # 连接官方 MCP 服务并验证网页调试（需先构建 Debug）
npm run test:native:browsing            # 普通链接跳转、SPA 路由和标签切换期间的宿主响应（需先构建 Debug）
npm run test:native:reload              # 刷新、写锁期间窗口响应与历史清除专项（需先构建 Debug）
npm run test:native:new-tab             # Widget 操作、GitHub 实际请求和 SQLite 重启恢复（需先构建 Debug）
npm run test:native:sidebar             # 侧栏调宽、真实视口和重启恢复专项（需先构建 Debug）
npm run test:native:resize              # 界面脚本阻塞时的窗口缩放、分屏视口和旧布局拒绝（需先构建 Debug）
npm run test:native:sleep               # 后台标签休眠、真实 TrySuspend/Resume 与设置开关专项
npm run test:native:reader              # 阅读提取、外观、查找、分屏与原网页恢复（需先构建 Debug）
npm run test:native:extensions          # 本地扩展生命周期和应用界面隔离（需先构建 Debug）
npm run test:native:chrome-store        # 使用真实 Chrome 网上应用店验证安装（需先构建 Debug，并能访问 Google）
```

原生冒烟测试需要先构建 Debug 程序；其他专项测试及其构建前提见 `package.json` 的 `test:native:*` 脚本。原生测试使用临时用户目录和本地测试网页；实际验证范围和已知测试限制见 [验证记录](docs/VALIDATION.md)。

## 架构

- `src/`：Vue 3、TypeScript、Pinia 界面；独立预览使用 `src/lib/preview.ts`。
- `native/`：Windows 宿主使用 winit 和 WebView2（`host.rs`），Linux 宿主使用 GTK 和 WebKitGTK（`linux/`）。两者共用 `model.rs` 的标签与工作区状态，以及 `storage.rs` 的会话和历史存储。
- `installer/`、`scripts/`：安装器、打包及测试脚本。
- `docs/`：源码分析、功能移植说明与验证记录。

受信的应用界面通过受限 IPC 与原生宿主通信；普通网页使用独立 WebView，不提供内部命令接口。应用不使用 Electron 或 iframe 作为网页浏览器。

## 已知限制

- 扩展支持本地解包目录和公开的 Chrome 网上应用店 Manifest V3 安装包。扩展浮窗在 WebView2 的普通页面环境中运行，依赖 Chrome 专用弹窗上下文的功能可能受限。扩展自动更新和侧栏暂不可用。
- 广告拦截后端尚未实现。侧栏文件夹目前为单层。
- 分屏组合可恢复，但分屏比例暂不跨重启保存；侧栏尚无原生浮动侧栏的边缘呼出。
- 后台标签休眠不检测页面里尚未提交的输入，也没有站点级的“保持唤醒”；播放声音、加载中与当前分屏的页面不会休眠。
- Windows 触控板手势、多屏混合 DPI 和部分窗口布局仍需更多硬件验证；网页缩略图可能显示最近捕获的画面或占位。
- 视觉和交互参考 Zigzag，但 Windows 字体、窗口及平台能力存在差异，不保证像素级一致。

更多细节见 [源码研究](docs/SOURCE_ANALYSIS.md)、[移植候选](docs/PORT_CANDIDATES.md)、[固定标签](docs/PINNED_TABS_PORT.md)、[首次引导](docs/ONBOARDING_PORT.md)、[设置](docs/SETTINGS_PORT.md)、[标签休眠](docs/TAB_SLEEP_PORT.md) 和 [验证记录](docs/VALIDATION.md)。

## 许可证与致谢

本项目采用 [Apache License 2.0](LICENSE)。Zigzag 及其他第三方组件的来源、许可和声明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) 与 [licenses/](licenses/)。
