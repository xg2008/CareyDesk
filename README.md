# CareyDesk v2.40

CareyDesk 是 Windows 11 x64 上的桌面栏和应用启动器。它基于 [Smooth](https://github.com/fursonek/smooth) 独立开发，退出后会恢复 Windows 原生任务栏。

## 多屏与超宽屏

在“设置 → 外观与任务栏”中可以分别选择每块显示器的底栏策略。主屏默认常显，开启全屏自动隐藏。副屏默认全屏隐藏，平时只显示本屏的运行应用、日期时间和回桌面按钮。关闭当前屏底栏可选“禁用”。在副屏启用完整栏后可以使用一键布局。

回桌面快捷键默认作用于鼠标所在屏，底栏按钮作用于本屏。悬停约 350 毫秒临时显示桌面，移开恢复。需要一起切换时选择“所有屏幕”。在“桌面项目分区”里开启“双击桌面空白处显隐分区”后，可以单独收起当前屏的卡片。

宽高比达到 2.05 的显示器播放 16:9 壁纸时，默认的智能宽屏模式按高度居中，左右羽化延展。全屏时只暂停对应显示器的动态壁纸。右键一键布局可直接选择适合当前比例的分栏，点击布局按钮撤销。原有配置首次加载时保留当前坐标。显示器数量、分辨率或相对位置变化时，程序按拓扑切换分区和窗口布局档案。加密备份合并其他拓扑，目录绑定留在本机。

## 项目分区与工具箱

右键桌面新建项目分区。默认目录为用户桌面，可在“桌面项目分区”中另选位置，选择是否生成快捷方式或隐藏重复图标。点加号新建子文件夹，拖入文件夹时保留原件。齿轮菜单可以复制路径、重命名或切换目录。安全迁移会在所选文件夹内创建同名目录，校验后把原目录送入回收站。仅切换模式直接使用所选目录。右键子文件夹可跨分区转移。

新建项目、子文件夹和重命名分区时，名称中的点号会转为短横线。分区内名称最多显示两行，悬停可查看全名。在分区的 `display_names` 中可用条目路径指定别名，打开和拖放仍使用原路径。

点底栏时钟可打开九宫格工具箱。首次使用“视频下载”会从 Arroxy 官方发布页下载独立便携版，核验 SHA-256 后启动。快捷键 Alt + T 可切换当前窗口置顶。剪贴板最多保留 10 条，置顶项优先保留。在“关于与维护”中可导出完整 JSON 设置，导入时会在本地配置目录备份原设置。配置可能含个人路径和订阅地址，请妥善保管。

### 配置同步

在“设置 → 配置同步”输入一条专属长口令，选择备份位置，点“立即备份”。换机时选同一位置，输入同一句口令，点“从云端还原”。口令忽略首尾空白和英文字母大小写。保存后留空即可沿用。旧版用户请先在原电脑输入新口令并备份一次，旧文件保留。

自动模式优先查找 Google Drive 桌面版的“我的云端硬盘”或“My Drive”下的 `CareyDesk/Sync`，也可以选择其他同步文件夹。目录不可用时使用你指定的 GitHub 私有仓库，需填写已有分支和拥有该仓库 Contents 读写权限的 PAT。每次只使用一个位置。网盘模式显示的成功表示已写入本地同步目录，请在网盘客户端确认上传完成。

每日备份默认关闭。开启后点“保存”，CareyDesk 会在运行期间按本地时间执行，默认 22:00，当天错过时会在下一次启动后补做一次。每份加密快照上限 1 MiB，只包含分类与固定项、窗口布局、项目分区及默认盘、播放器、红点静音、快捷键与外观设置。项目文件和剪贴板历史不随配置迁移。还原前会在本机备份原设置。

`.cdsync` 使用 PBKDF2-HMAC-SHA256 和 AES-256-GCM。每次备份生成随机 16 字节盐，密钥派生使用 60 万次迭代。文件名和密钥使用不同前缀。文件名可用于验证猜测，请使用随机、独有的长口令并妥善保管。Windows DPAPI 保护本机的口令与 PAT，文件位于 `%LOCALAPPDATA%\CareyDesk\sync-secret.dat`。不要把本机数据目录选作网盘同步目录。

### 可选任务管理器

“设置 → 实用工具”默认使用 CareyTaskMgr。选用 Argus 后，首次打开任务管理时会单独下载官方便携版并校验。下载或启动失败时会尝试打开内置工具。安装包和工具压缩包都不包含 Argus 或 Arroxy。

## v2.11 默认只显示底部任务栏

点击时钟进入“通知”可查看 T3 Code 最近七天的任务结果、审批和输入请求、方案、定时任务及工作流，最多保留 50 条。后台只读本机状态库。点击卡片可唤起 T3，关闭记录仅保存在 CareyDesk 本地。

从 v2.00 或 v2.10 升级后，顶栏会关闭一次。点击问候语或时钟打开 Home。工作台保留在右上角，日历与通知各有一个标签页。需要顶栏时，打开“设置 → 外观 → 顶部菜单栏”。重启后会保留选择。

- 点 Home 搜索框或双击 Ctrl 可搜索。点音乐条进入黑胶歌词页。工具箱提供任务管理、磁盘分析、磁盘维护、格式转换、桌面分区和设置。右键“桌面分区”可管理分区。
- 右键底栏空白处或问候语可直达常用功能。“一键卸载并还原”须再次确认，默认保留个人数据。右键文件夹图标可用系统资源管理器打开。
- 按 Win + Shift + I 或拖入底栏可打开转换环。图片可转格式或合并为 PDF。单独选择 DOCX、XLSX、PPTX 或 PDF 时可将可读文字导出为 TXT 或 HTML，不保留原排版，不支持扫描件识别。

## v2.10 新功能

- 桌面毛玻璃收纳分区可以卷起、锁定或绑定目录。虚拟分区只收纳快捷方式，绑定目录后拖入文件会复制到该目录。
- 双击 Ctrl 可用拼音查找应用，在指定目录搜索 Office 文档和 PDF 内容。把图片拖到转换环可离线转换格式，也可将多张图片合成 PDF。
- 文件管理器支持原地省空间解压和图片转换。任务管理器可查询文件占用，按网卡和 GPU 查看负载。磁盘维护窗口提供重复文件检查、软件卸载和启动项管理，操作前请核对所选项目。

## v2.00 功能

- 顶部菜单栏可搭配灵动岛或刘海。音乐和动态提示移到顶部后，底栏与 Home 自动隐藏重复内容。关闭相应功能后，原有显示偏好恢复。外观可选深浅液态玻璃和高斯模糊预设。
- 播放器支持旋转黑胶和全屏双语歌词。在“播放器与歌词”中可以调整多源同步歌词的顺序与时间偏移，导入汽水音乐分享链接或粘贴 LRC。在线匹配会向歌词服务发送曲名和艺人信息，可关闭“启用同步歌词”。
- 桌面可常驻 7 种小组件，包括时钟、天气、性能环、音乐、日历、待办和倒计时。右键可调整尺寸或锁定位置。
- 安装包默认包含改编自 [HuhDept/WinRust](https://github.com/HuhDept/WinRust) 的 5 件纯 Rust 实用工具，分别用于文件管理、任务管理、看图、磁盘分析和维护。扫描只列出占用空间的文件，不会自动删除。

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

## 材质与可选壁纸

在「设置 → 外观与任务栏」选择跟随系统或点击材质预览。默认按材质查找本地壁纸，关闭后立即显示 Windows 原桌面。安装包不内嵌壁纸。可在设置页按需下载，关闭「播放动态壁纸」后仍可显示静态图。可用「导入本地壁纸」将单个文件复制到当前槽位，也可将可选的 `CareyDesk-wallpapers.zip` 解压到 `%LOCALAPPDATA%\CareyDesk\wallpapers`。该目录优先于程序旁的 `wallpapers` 文件夹。

| 材质 | 文件主名 |
| --- | --- |
| 哑光黑曜石 | `blackgold` |
| 陶瓷白 | `whitegold` |
| 半透明冰晶 | `shadow` |

每块屏幕按实际像素宽高比单独选图。下限依次为 2.80（`32x9`）、2.05（`21x9`）、1.68（`16x9`）、1.48（`16x10`）、1.00（`4x3`），竖屏用 `9x16`。例如 3:2 按 1.50 归入 `16x10`。原生超宽素材直接显示。

每个目录内先找对应比例，例如 `whitegold_32x9.mp4`，再找 `whitegold.mp4`，然后按宽高比的对数距离选最近的横屏素材。竖屏缺少专用和通用文件时从 4:3 开始回退。静态图片遵循相同规则。同一目录优先播放 MP4，再尝试 JPG、PNG、WebP 或 JPEG。视频静音循环，H.265 需要系统具备 HEVC 解码能力。找不到可用文件时保持原桌面。壁纸在 Explorer 图标下方单独显示，关闭、退出或卸载均不改写系统壁纸。为保护个人文件，替换同名资源时会保留带时间戳的旧文件。

白金和半透壁纸默认开启白羊慢跟随，黑金壁纸始终保持原画。可在壁纸同目录放置 `wallpaper-landmarks.json` 校准正面构图。每个点为原图左上角起算的 `[水平比例, 垂直比例]`，左右按观看者视角区分。修改后关开跟随即可重读。优先读取实际文件主名对应的键，例如 `shadow_9x16`。缺失或无效时回退到下方旧键，再回退至内置值。

```json
{
  "whitegold": {"face":[0.5,0.429],"nose":[0.5,0.493],"chin":[0.5,0.585],"left_eye":[0.454,0.384],"right_eye":[0.546,0.384]},
  "shadow": {"face":[0.5,0.436],"nose":[0.5,0.506],"chin":[0.5,0.602],"left_eye":[0.452,0.393],"right_eye":[0.548,0.393]}
}
```

「配套金属光标」默认跟随材质，可固定主题或关闭。切换只影响当前 Windows 会话，退出时重新加载用户保存的系统指针方案。拖动流光可独立关闭，开启时仅在拖动、快速移动和点击时绘制。用 `CareyDesk.exe --render cursors cursors.png` 可离屏预览，不切换系统指针。

## 安装、更新与还原

核对 `SHA256SUMS.txt` 后运行 `CareyDesk_v2.40_Setup.exe`。安装器和所有程序均使用当前用户权限（`asInvoker`）。首次安装可取消勾选实用工具箱。再次运行安装器可选“升级 / 修复”或“一键卸载并还原”。卸载会退出本安装目录的程序，还原任务栏和看图器关联，移除自启、快捷方式和安装文件。个人配置与待办默认保留，可勾选清除。

安装工具箱后，CareyDesk 和 CareyFiles 默认用 CareyPhoto 打开图片，不弹出默认应用设置。Windows 已保护的默认选择保持不变。关闭“设置 → 实用工具 → 默认使用秒开看图器”即可还原 CareyDesk 改过的关联。升级保留 `config.toml` 中的 `photo_viewer_default = false`。

在设置中开启更新检查后，CareyDesk 可从本项目的 GitHub Release 获取主程序与工具包，核对大小和 SHA-256，整包更新并在启动失败时回退。首次安装未选工具箱的用户可重新运行安装器补装。静默安装或升级可用 `/silent` 或 `--silent`，退出码 0 表示成功，1 表示失败，2 表示参数无效，3 表示已有安装器在运行。

程序意外中断时，可在开始菜单选择“恢复 Windows 原生任务栏”。

问候语优先使用设置里的称呼。应用会在本机读取窗口、近期文件和项目目录等信息。工作台与媒体入口依赖另行运行的本机 CareyDock，文件夹登记接口仅监听本机回环端口 47890。CareyClash 和 CareyDock 均不随安装包分发。剪贴板历史可在隐私设置中关闭。

## 从源码构建

在 Windows x64 上安装 Rust 1.90 或更高版本、匹配的 Windows 链接器与资源编译工具。安装器由 crates/setup 使用 Rust 和 Win32 构建。使用 PowerShell 在仓库根目录执行以下命令。

```powershell
cargo test --manifest-path companion/Cargo.toml --workspace --locked --target-dir companion/target
cargo build --manifest-path companion/Cargo.toml --workspace --release --locked --target-dir companion/target
cargo check --workspace --locked
cargo test --workspace --locked
cargo build --workspace --release --locked
.\scripts\build_installer.ps1 -NoDesktopCopy -ToolsDir .\companion\target\release
```

发布文件输出到 `release`。主程序默认从 `target\release` 或 `$env:CARGO_TARGET_DIR\release` 读取。打包脚本优先查找 `companion\target\release`，也可用 `-ToolsDir .\companion\target\release` 指定本次伴生构建目录。若使用本版构建所用的 Rust GNU 工具链和 LLVM-MinGW，可在以上命令前设置以下环境变量，让 Rust 使用自带的链接库。

```powershell
$env:RUSTFLAGS = '-C link-self-contained=yes -C linker=rust-lld -C linker-flavor=ld.lld'
$env:RUSTFLAGS += " --remap-path-prefix=$HOME=/build/home --remap-path-prefix=$((Get-Location).Path)=/build/CareyDesk"
$env:WINDRES = (Get-Command windres.exe).Source
$env:AR = (Get-Command ar.exe).Source
```

Cargo 版本为 `2.4.0`，公开显示为 `2.40`。发布标签请使用 `v2.4.0`，以便旧版更新器正确识别。安装包的 `--verify-payload` 只核验内置文件并输出 SHA-256，不执行安装。v1.01 的内置更新只下载主程序，首次升级请用安装包补齐工具箱。发布时上传 `CareyDesk_v2.40_Setup.exe`、`CareyDesk.exe` 和 `CareyDesk-tools.zip`。如需壁纸同步，同时提供 `CareyDesk-wallpapers.zip` 与 `SHA256SUMS.txt`。对外分发时请提供同一提交的完整对应源码和构建脚本。

### 本地验证

用 `CareyDesk.exe --render tactile-panels panels.png` 渲染示例面板，另可选 `tactile-3materials` 和 `tactile-8sculptures`。示例不读取个人剪贴板。

构建方案 B 时先运行 `python scripts/build_wallpapers.py --root <导出目录的父目录>`（默认临时目录，需要 ffprobe）。脚本校验源文件，全程保留原始媒体字节，按原图在各比例画布上的位置换算地标，写出 `release` 下的 ZIP、字节数和校验表，解压逐项核对。之后构建安装器会记录该包的 SHA-256。将匹配的 ZIP 放在安装器旁即可离线安装壁纸。

设置页按需下载会核对 GitHub 资产摘要和校验表。已通过设置或配套安装器安装的壁纸包，随本机版本的更新检查同步。资源先在临时目录中解压验证，再原子替换 `wallpapers/.careydesk-active` 指向的版本。旧版本保留在独立的 `pack-<SHA256>` 目录。失败时原指针不变。用户直接放在 `wallpapers` 根目录的自定义文件优先，托管包其次，程序旁的目录最后。

在 Windows 上设置环境变量 `CAREY_WALL_ZIP` 为发布 ZIP 的绝对路径，`CAREY_WALL_B` 为其解压目录，运行 `cargo test --workspace --locked` 可执行真实安装事务和 18 组静态加载、静音视频循环及地标检查。测试使用临时目录和离屏合成表面。

在有交互桌面的 Windows 机器上，可将环境变量 `CAREY_WALL_FIXTURES` 设为测试素材目录，再运行 `cargo test -p smooth-shell --locked native_hidden_target_and_loop -- --nocapture`。测试仅读取该目录里存在的 `frame.jpg`、`frame.png`、`frame.webp`、`h264.mp4` 和 `h265.mp4`。视频可用方案 B 的 8 秒 H.264 片段。测试在隐藏窗口检查循环、静音和窗口回收，不改写系统壁纸。

## Credits and licence

Thanks to Szymon (fursonek) and the [Smooth](https://github.com/fursonek/smooth) contributors. CareyDesk is a modified version of Smooth, distributed under [GNU GPL-3.0-only](LICENSE), without warranty. Changes by CareyDesk contributors through 2026-12-29.

Thanks to Lemxy and the [HuhDept/WinRust](https://github.com/HuhDept/WinRust) contributors for the companion utilities, licensed under MIT OR Apache-2.0. See the [attribution](companion/THIRD_PARTY_NOTICES.md), [MIT licence](companion/LICENSE-MIT) and [Apache licence](companion/LICENSE-APACHE). Installed copies of these three files are in `tools/`.

The original dual MIT or Apache-2.0 licences for [motion](crates/motion), [shapes](crates/shapes) and [compose](crates/compose) are preserved in their respective directories. Weather data by [Open-Meteo](https://open-meteo.com) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Windows is a Microsoft trademark. This project is independent of Microsoft.
