# CareyDesk 伴生工具

这是独立的 Windows Cargo 工作区。主仓库排除了本目录，依赖版本由本目录的 Cargo.lock 固定。请随程序保留 [上游声明](THIRD_PARTY_NOTICES.md) 和两份许可证。

| 程序 | 用途 |
| --- | --- |
| CareyFiles.exe | 文件管理、本地搜索、归档解压、原地省空间解压、图片格式转换和合并 PDF。picker 作为库链接 |
| CareyPhoto.exe | 使用 Windows WIC 看图。WebP、HEIC、AVIF 需要系统有相应解码器 |
| CareyTaskMgr.exe | 进程页的“文件占用”可查询文件或文件夹。性能页按网卡显示上下行速率，GPU 计数器不可用时显示 N/A |
| CareyDisk.exe | 磁盘树图。可传盘符，Tab 换盘，F5 重新扫描。右上角“磁盘维护”以当前目录为起点 |
| CareyClean.exe | 交互终端无参数启动，或使用 `CareyClean.exe --tools` 打开维护窗口。命令行扫描仍只读，如 `CareyClean.exe D: --top 20 --depth 2 --json`。旧版删除和隔离参数返回退出码 2 |

五个程序均声明 asInvoker。磁盘扫描无法读取 NTFS 原始卷时，自动改用目录遍历。无权访问的目录会跳过，统计可能小于磁盘实际占用。目录遍历不会跟随重解析点。CareyFiles 不注册系统文件关联。用户主动打开其他要求管理员权限的程序时，Windows 仍可要求确认。

## 磁盘维护

重复文件扫描跳过重解析点、离线文件、硬链接和空文件。每组按路径排序，保留首份。选中一组后可确认回收其余副本。回收前会重新核验内容，仅支持本地固定盘上的普通路径。如果 Windows 提示永久删除，请取消。移入回收站后，清空回收站才会释放磁盘空间。

软件卸载页可搜索名称、版本或发布商。确认时可检查原厂卸载命令。程序不会主动提权，需管理员权限的卸载操作可能无法完成。启动项页仅允许变更用户项目。Run 值的原始类型与数据保存在 `HKCU\Software\CareyDesk\DisabledRun`，启动文件移至启动文件夹同级的 `CareyDesk.DisabledStartup`，还原时遇到同名项会停止。

## 解压与转换

选中一个压缩包，点击操作栏的解压图标或右键选择“原地省空间解压”。确认后在同目录新建文件夹，逐项写入、回读并核对内容，全部成功后删除源包。执行期间仍需容纳原包和解压结果。取消、校验失败或磁盘不足时保留源包和已写入的文件。遇到分卷、链接、加密或缺少所需校验信息时可改用普通解压并保留原包。TAR 和 RAR 依赖系统已有的 archiveint.dll。

在图片右键菜单中选择“快捷转换格式”。动画只取首帧。多选转 PDF 会合并为一个文件，保存在首张图片旁。输出文件名自动避让已有文件。

## 看图与主题

将 CareyPhoto.exe 和 CareyFiles.exe 放在同一目录。在 `%LOCALAPPDATA%\CareyDesk\config.toml` 编辑已有分节或添加缺失分节。

```toml
[tools]
photo_viewer_default = true

[look]
theme = "auto"
```

便携模式优先使用 SMOOTH_HOME 指定的配置目录。常规模式下若本地配置不存在，则兼容旧版漫游配置。每次打开图片时读取开关，缺省为 true。关掉开关、缺少同目录程序或无法创建进程时使用 Windows 默认关联。支持 jpg、jpeg、jfif、png、bmp、gif、tif、tiff、webp、heic 和 avif，忽略大小写。主题支持 dark、light 和跟随 Windows 的 auto。维护窗口读取主题与主色设置，CareyClean 的命令行输出使用当前终端配色。

## Windows GNU 构建

从此目录执行。构建 CareyFiles 时直接复用上级仓库中的 `crates/core/src/converter.rs` 及其测试文件。需要 x86_64-pc-windows-gnu Rust 工具链，PATH 中有 LLVM-MinGW 的 windres 和 ar。

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'CareyDesk\tools-target'
$env:RUSTFLAGS = '-C link-self-contained=yes -C linker=rust-lld -C linker-flavor=ld.lld'
$env:WINDRES = (Get-Command windres.exe).Source
$env:AR = (Get-Command ar.exe).Source
cargo check --workspace --locked
cargo test --workspace --locked
cargo build --workspace --release --locked
```

可执行文件在 `$env:CARGO_TARGET_DIR\release` 中。测试依赖已缓存时可加 `--offline`。使用新终端运行主仓库测试，以免沿用伴生工具输出目录。
