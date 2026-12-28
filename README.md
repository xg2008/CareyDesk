# CareyDesk 融合测试版（程序版本 v1.01）

**特别感谢 [Smooth](https://github.com/fursonek/smooth) 作者 Szymon（[fursonek](https://github.com/fursonek)）和所有贡献者。** CareyDesk 基于 Smooth 的 Rust 桌面外壳开发，沿用 [GNU GPL v3.0](LICENSE)（GPL-3.0-only）。这是独立维护的衍生版本。

CareyDesk 是 Windows 11 x64 的悬浮毛玻璃桌面栏和应用启动器。本地测试包来自 `feat/v2-fusion`，沿用 v1.01 的版本号和安装路径。公开的 v1.01 标签对应旧版。请用随本次构建提供的源码包和 SHA-256 核对文件。

## 2026-12-28 融合版改动

- 默认开启顶栏与灵动岛。音乐和动态提示移到顶部，底栏保留截图拖放。关闭顶栏或灵动岛后，底栏状态和提示恢复，主面板按原有偏好显示音乐。
- 在“播放器与歌词”中可调整歌词源顺序和时间偏移，导入汽水音乐分享链接或粘贴 LRC。播放器支持黑胶、封面和全屏双语歌词。在线匹配会向歌词服务发送曲名、艺人等信息，可关闭“启用同步歌词”。
- 在“桌面小组件”中可启用时钟、天气、性能环、音乐、日历、待办和倒计时。右键可调整尺寸或锁定位置。外观设置新增玻璃预设。

## 相对 Smooth 的改动

CareyDesk 贡献者于 2026-12-27 基于 [Smooth 54532c4](https://github.com/fursonek/smooth/commit/54532c464760170e32c128003fa35e560bff170e) 制作此版本。主要改动集中在桌面栏、窗口管理、中文界面和 Windows 安装器。

- 针对中文使用场景增加智能分类岛，可在设置里手动调整应用归属。
- 微信和企业微信合并到同一社交岛，保留各自的窗口入口。
- 开始菜单、分时问候语和文件资源管理器常驻底栏。
- 再次点击应用图标可收起或重显窗口，CareyClash 也支持此操作。
- 返回桌面前记住窗口顺序和最大化状态，再次切换时恢复。
- “完全退出”会核对程序路径和进程身份，优先请求正常关闭，保护系统进程及 CareyClash 后台服务。
- 调整悬浮窗口的布局，减少 Wallpaper Engine 将桌面栏误判为全屏应用而暂停壁纸的情况。
- 与支持联动的 CareyClash 实时毛玻璃窗口共享图标位置，窗口底边与栏顶保持 10 px 间距。

## 安装与退出

核对本次构建的 SHA-256 后再运行 `CareyDesk_v1.01_Setup.exe`。默认按当前用户安装，会替换同路径下的旧程序并保留已有配置。退出 CareyDesk 会恢复系统任务栏。若程序意外中断，可在开始菜单选择“恢复 Windows 原生任务栏”。

问候语优先使用设置里的称呼。应用会在本机读取窗口、近期文件和项目目录等信息。工作台与媒体入口依赖另行运行的本机 CareyDock，文件夹登记接口仅监听本机回环端口 47890。CareyClash 和 CareyDock 均不随安装包分发。剪贴板历史可在隐私设置中关闭。

## 从源码构建

在 Windows x64 上安装 Rust 1.90 或更高版本、匹配的 Windows 链接器与资源编译工具，以及 .NET Framework 4.x 的 C# 编译器和 WPF。使用 PowerShell 在仓库根目录执行以下命令。

```powershell
cargo check --workspace --locked
cargo test --workspace --locked
cargo build --workspace --release --locked
.\scripts\build_installer.ps1 -NoDesktopCopy
```

安装包输出到 `release`。若使用本版构建所用的 Rust GNU 工具链和 LLVM-MinGW，可在以上命令前设置以下环境变量，让 Rust 使用自带的链接库。

```powershell
$env:RUSTFLAGS = '-C link-self-contained=yes -C linker=rust-lld -C linker-flavor=ld.lld'
$env:WINDRES = (Get-Command windres.exe).Source
$env:AR = (Get-Command ar.exe).Source
```

Cargo 内部包版本为 `1.0.1`，显示版本为 `1.01`。安装器脚本校验程序资源版本和安装界面版本。安装包包含本说明及 [GPL 全文](LICENSE)。对外分发时请随包提供同一提交的完整对应源码和构建脚本。

## Credits and licence

CareyDesk is a modified version of [Smooth](https://github.com/fursonek/smooth) by Szymon (fursonek) and contributors. Changes by CareyDesk contributors through 2026-12-28. The program is distributed under GNU GPL version 3 only, without warranty. The accompanying source archive for this local fusion build includes the build scripts and installer source.

The original dual MIT or Apache-2.0 licences for [motion](crates/motion), [shapes](crates/shapes) and [compose](crates/compose) are preserved in their respective directories. Weather data by [Open-Meteo](https://open-meteo.com) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Windows is a Microsoft trademark. This project is independent of Microsoft.
