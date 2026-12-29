# WinRust attribution

The CareyDesk companions are adapted from [HuhDept/WinRust](https://github.com/HuhDept/WinRust/tree/56147e430059fe873f6466051f44c561ee0b118a), revision `56147e430059fe873f6466051f44c561ee0b118a`.

Copyright (c) 2026 Lemxy

WinRust provides its code under **MIT OR Apache-2.0**. Both complete license texts are included in [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE). Keep this notice and the license texts with redistributed copies.

Thank you to Lemxy and the WinRust contributors for the Windows implementations, icons, translations and tests. The upstream paths used here are `common` and the plugin directories `rust-explorer` (including the picker library), `rtaskmgr-win32`, `photoview`, `wiztree` and `rs-du`.

CareyDesk changes include a separate Cargo workspace, executable names and resources, per-user settings, local photo dispatch, directory traversal on raw volume failure, and removal of the desktop replacement, elevation, system tuning and destructive cleanup entry points. The original WinRust installer and services are not bundled. The parent CareyDesk project retains its own GPL-3.0-only license.
