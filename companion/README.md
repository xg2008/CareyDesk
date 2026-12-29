# CareyDesk 伴生工具

这是独立的 Windows Cargo 工作区。主仓库排除了本目录，依赖版本由本目录的 Cargo.lock 固定。请随程序保留 [上游声明](THIRD_PARTY_NOTICES.md) 和两份许可证。

| 程序 | 用途 |
| --- | --- |
| CareyFiles.exe | 文件管理、本地搜索、多线程 ZIP 打包和解包、7z 解包。picker 作为库链接 |
| CareyPhoto.exe | 使用 Windows WIC 看图。WebP、HEIC、AVIF 需要系统有相应解码器 |
| CareyTaskMgr.exe | 进程、性能、启动项和服务查看。仅在当前权限允许时结束选定进程 |
| CareyDisk.exe | 磁盘树图。可传盘符，Tab 换盘，F5 重新扫描 |
| CareyClean.exe | 只读命令行扫描。示例 `CareyClean.exe D: --top 20 --depth 2 --json`。默认扫描 C 盘，旧版删除和隔离参数会返回退出码 2 |

五个程序均声明 asInvoker。磁盘扫描无法读取 NTFS 原始卷时，自动改用目录遍历。无权访问的目录会跳过，统计可能小于磁盘实际占用。目录遍历不会跟随重解析点。CareyFiles 不注册系统文件关联。用户主动打开其他要求管理员权限的程序时，Windows 仍可要求确认。

## 看图与主题

将 CareyPhoto.exe 和 CareyFiles.exe 放在同一目录。在 `%LOCALAPPDATA%\CareyDesk\config.toml` 编辑已有分节或添加缺失分节。

```toml
[tools]
photo_viewer_default = true

[look]
theme = "auto"
```

便携模式优先使用 SMOOTH_HOME 指定的配置目录。常规模式下若本地配置不存在，则兼容旧版漫游配置。每次打开图片时读取开关，缺省为 true。关掉开关、缺少同目录程序或无法创建进程时使用 Windows 默认关联。支持 jpg、jpeg、jfif、png、bmp、gif、tif、tiff、webp、heic 和 avif，忽略大小写。主题支持 dark、light 和跟随 Windows 的 auto。CareyClean 使用当前终端配色。

## Windows GNU 构建

从此目录执行。需要 x86_64-pc-windows-gnu Rust 工具链，PATH 中有 LLVM-MinGW 的 windres 和 ar。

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
