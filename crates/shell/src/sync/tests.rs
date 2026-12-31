use super::*;
use backend::{select, Backend};

fn temp() -> PathBuf {
    let path = std::env::temp_dir().join(crate::fences::new_zone("sync-test").id);
    fs::create_dir(&path).unwrap();
    path
}
#[test]
fn daily_catches_up_only_once_per_local_day() {
    let mut s = Settings::default();
    let now = 22 * 3600;
    assert!(!s.due(now));
    s.daily = true;
    assert!(!s.due(now - 1));
    assert!(s.due(now));
    assert!(s.due(now + 600));
    s.attempted = Some(0);
    assert!(!s.due(now + 1200));
    assert!(!s.due(DAY));
    s.time = "00:05".into();
    assert!(s.due(DAY + 300));
    for t in ["24:00", "12:60", "12:0", "-1:10", "12:aa"] {
        s.time = t.into();
        assert!(!s.due(DAY + now));
    }
}
#[test]
fn auto_prefers_folder_and_manual_modes_never_fall_back() {
    let dir = PathBuf::from("fixture");
    let repo = "org/repo";
    assert_eq!(select(Mode::Auto, Some(dir.clone()), repo), Ok(Backend::Folder(dir.clone())));
    assert!(matches!(select(Mode::Auto, None, repo), Ok(Backend::Github(_))));
    assert!(matches!(select(Mode::Github, Some(dir), repo), Ok(Backend::Github(_))));
    assert!(select(Mode::Drive, None, repo).is_err());
    for bad in ["x", "../x", "a/..", "a/b?ref=main", "a/b/c", "a/"] {
        assert!(select(Mode::Github, None, bad).is_err());
    }
}
#[test]
fn local_load_and_cloud_restore_remove_only_dedicated_pins() {
    let mut local = Config::parse(
        r#"[bar]
pins = ['Steam', 'com.soda.music', '115.Life115.Desktop', 'BaiduNetdisk.exe', 'X:\Apps\cloudmusic.exe', 'X:\Tools\PotPlayerMini64.exe', 'Edge']
tray_pins = ['app:cloudmusic:1', 'app:vlc:2']"#,
    );
    assert_eq!(local.bar.pins.as_ref().unwrap(), &["Steam", r"X:\Tools\PotPlayerMini64.exe", "Edge"]);
    local.bar.toggle_tray_pin("app:sodamusic:1");
    local.bar.toggle_tray_pin("app:onedrive:2");
    assert_eq!(local.bar.tray_pins, ["app:vlc:2"]);
    let mut cloud = Config::default();
    cloud.bar.pins = Some(["Steam", "Spotify", "GoogleDriveFS.exe", "Edge", "AppleInc.AppleMusic_x!App", "T3", "Dropbox", "阿里云盘"].map(String::from).to_vec());
    let merged = snapshot::merge(&local, &snapshot::export(&cloud).unwrap()).unwrap();
    assert_eq!(merged.bar.pins.unwrap(), ["Steam", r"X:\Tools\PotPlayerMini64.exe", "Edge", "T3"]);
    assert_eq!(Config::parse("[bar]\npins = ['QQ音乐']").bar.pins, Some(vec![]));
    assert!(Config::parse("[bar]").bar.pins.is_none());
}

#[test]
fn allowlist_excludes_clipboard_credentials_and_local_state_in_both_directions() {
    let mut c = Config::default();
    c.general.name = "demo-user".into();
    c.feeds.clipboard = true;
    c.bar.pins = Some(vec!["pinned".into()]);
    c.general.music_player = "player".into();
    c.bar.muted_badge_apps.push("muted".into());
    c.bar.drawer_groups.insert("app".into(), "group".into());
    c.fences.zones.push(crate::fences::new_zone("sample"));
    c.fences.zones[0].desktop_link = Some("local-only.lnk".into());
    let bytes = snapshot::export(&c).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    for field in ["clipboard", "stash", "local-only", "feeds", "tools", "ai", "desktop_link", "token", "password"] {
        assert!(!text.contains(&format!("\"{field}\"")), "{field}")
    }
    let mut data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    data["feeds"] = serde_json::json!({"clipboard":true});
    data["general"]["token"] = "local-only".into();
    data["bar"]["pins"].as_array_mut().unwrap().push(r"X:\private\app.exe".into());
    let mut local = Config::default();
    local.feeds.clipboard = false;
    let merged = snapshot::merge(&local, &serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(merged.general.name, "demo-user");
    assert!(!merged.feeds.clipboard);
    assert_eq!(merged.general.music_player, "player");
    assert_eq!(merged.bar.pins, c.bar.pins);
    assert_eq!(merged.bar.drawer_groups, c.bar.drawer_groups);
    assert_eq!(merged.bar.muted_badge_apps, c.bar.muted_badge_apps);
    assert!(merged.fences.zones[0].desktop_link.is_none());
    assert!(snapshot::merge(&local, b"{}").is_err());
}
#[test]
fn dpapi_isolated_from_preferences_and_randomized() {
    let dir = temp();
    let path = dir.join(SECRET);
    let token = crate::fences::new_zone("unit").id;
    let passphrase = crate::fences::new_zone("secret").id;
    let c = Credentials { token: token.clone(), passphrase: passphrase.clone() };
    c.save(&path).unwrap();
    let data = fs::read(&path).unwrap();
    assert!(!data.windows(token.len()).any(|w| w == token.as_bytes()));
    assert!(!data.windows(passphrase.len()).any(|w| w == passphrase.as_bytes()));
    let read = Credentials::read(&path).unwrap();
    assert_eq!(read.token, token);
    assert_eq!(read.passphrase, passphrase);
    assert!(!serde_json::to_string(&Settings::default()).unwrap().contains(&token));
    assert!(!serde_json::to_string(&Config::default()).unwrap().contains(&token));
    c.save(&path).unwrap();
    assert_ne!(fs::read(&path).unwrap(), data);
    assert!(crypto::dpapi(&data[..data.len() / 2], false).is_err());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
#[test]
fn legacy_account_is_ignored_without_losing_preferences_or_token() {
    let old = r#"{"account":"legacy","branch":"archive","time":"21:15","daily":true}"#;
    let s: Settings = serde_json::from_str(old).unwrap();
    assert!(s.daily && s.branch == "archive" && s.time == "21:15");
    assert!(serde_json::to_value(s).unwrap().get("account").is_none());
    let cfg: Config = serde_json::from_str(r#"{"account":"legacy"}"#).unwrap();
    assert_eq!(cfg, Config::default());
    let c: Credentials = serde_json::from_str(r#"{"name":"legacy","key":{},"token":"mock"}"#).unwrap();
    assert!(c.passphrase.is_empty() && c.token == "mock");
}

#[test]
fn passphrase_normalizes_only_ascii_case_and_outer_whitespace() {
    let name = |s: &str| Passphrase::new(s).unwrap().name().unwrap();
    assert!(Passphrase::new(" \t\n").is_err());
    assert_eq!(name("  测试 +ÄB!\t"), name("测试 +Äb!"));
    for other in ["测试 +äb!", "测试+Äb!", "测试 +Äb?", "测试 +Äc!"] {
        assert_ne!(name(other), name("测试 +Äb!"));
    }
    assert!(Field::SyncPass.masked(false) && !Field::SyncPass.masked(true));
    assert!(Field::SyncPat.masked(true) && Field::SyncPass.secret());
}

#[test]
fn portable_format_authenticates_profile_nonce_tag_and_ciphertext() {
    let pass = Passphrase::new(" TEST ").unwrap();
    let name = pass.name().unwrap();
    let bytes = pass.seal(&name, b"sample").unwrap();
    assert_eq!(&bytes[..8], b"CDSYNC\0\x02");
    assert_eq!(Passphrase::new("test").unwrap().open(&name, &bytes).unwrap(), b"sample");
    assert_eq!(Passphrase::new("other").unwrap().open(&name, &bytes), Err(INVALID));
    assert_eq!(pass.open("other", &bytes), Err(INVALID));
    for index in [0, 7, 8, 24, 36, 52] {
        let mut bad = bytes.clone();
        bad[index] ^= 1;
        assert_eq!(pass.open(&name, &bad), Err(INVALID));
    }
    assert!(pass.open(&name, &bytes[..50]).is_err());
    assert_eq!(crypto::base64(b"abc").unwrap(), "YWJj");
    assert_eq!(crypto::unbase64("YWJj\r\nZA==").unwrap(), b"abcd");
    assert_eq!(crypto::unbase64(&crypto::base64(&bytes).unwrap()).unwrap(), bytes);
}

#[test]
fn drive_roundtrip_wrong_password_cannot_overwrite_local_or_remote() {
    let dir = temp();
    let mut s = Settings { mode: Mode::Drive, folder: dir.clone(), daily: true, ..Default::default() };
    let cfg = Config::default();
    let pass = " Test-样例 ";
    let path = dir.join(SECRET);
    let remote = dir.join(Passphrase::new(pass).unwrap().name().unwrap());
    run(&mut s, Command::Save, pass, "", &cfg, &path).unwrap();
    assert!(!remote.exists());
    run(&mut s, Command::Backup, "", "", &cfg, &path).unwrap();
    let bytes = fs::read(&remote).unwrap();
    let secret = fs::read(&path).unwrap();
    assert!(run(&mut s, Command::Restore, "other", "", &cfg, &path).is_err());
    assert_eq!(fs::read(&path).unwrap(), secret);
    let bad = dir.join(Passphrase::new("other").unwrap().name().unwrap());
    fs::copy(&remote, &bad).unwrap();
    for command in [Command::Restore, Command::Backup] {
        assert_eq!(run(&mut s, command, "other", "", &cfg, &path), Err(INVALID));
        assert_eq!(fs::read(&bad).unwrap(), bytes);
        assert_eq!(fs::read(&path).unwrap(), secret);
    }
    fs::remove_file(bad).unwrap();
    run(&mut s, Command::Daily, "", "", &cfg, &path).unwrap();
    let renewed = fs::read(&remote).unwrap();
    assert_ne!(&renewed[8..24], &bytes[8..24]);
    assert_ne!(&renewed[24..36], &bytes[24..36]);
    fs::remove_file(&path).unwrap();
    let (_, result) = run(&mut s, Command::Restore, "test-样例", "", &cfg, &path).unwrap();
    assert_eq!(result.unwrap(), snapshot::export(&cfg).unwrap());
    fs::remove_file(path).unwrap();
    fs::remove_file(remote).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn old_snapshot_upgrades_icons_and_keeps_local_material() {
    use smooth_core::config::{IconStyle, MaterialMode, MaterialTheme};
    let mut cfg = Config::default();
    cfg.bar.material_mode = MaterialMode::Manual(MaterialTheme::PorcelainWhite);
    cfg.bar.prefer_frost = true;
    cfg.fences.zones.push(crate::fences::new_zone("legacy"));
    cfg.fences.zones[0].display_names.insert("entry".into(), "Label".into());
    let mut old: serde_json::Value = serde_json::from_slice(&snapshot::export(&cfg).unwrap()).unwrap();
    old["fences"]["zones"][0].as_object_mut().unwrap().remove("display_names");
    cfg.general.name = "receiver".into();
    cfg.bar.app_order = vec![r"X:\local\app.exe".into()];
    old["general"].as_object_mut().unwrap().remove("name");
    let bar = old["bar"].as_object_mut().unwrap();
    for key in ["material_mode", "prefer_frost", "icon_style", "cursor", "cursor_trail", "trail_strength", "wallpaper", "wallpaper_video", "gaze", "app_order"] {
        bar.remove(key);
    }
    cfg.bar.wallpaper_video = false;
    old["bar"]["jelly_icons"] = false.into();
    let restored = snapshot::merge(&cfg, &serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(restored.fences.zones[0].display_names, cfg.fences.zones[0].display_names);
    assert_eq!(restored.general.name, "receiver");
    assert_eq!(restored.bar.app_order, cfg.bar.app_order);
    assert!(!restored.bar.wallpaper_video);
    assert_eq!(restored.bar.icon_style, IconStyle::Classic);
    assert_eq!(restored.bar.material_mode, cfg.bar.material_mode);
    assert!(restored.bar.prefer_frost);
}

#[test]
fn encrypted_v230_preferences_travel_both_ways_without_device_paths() {
    use smooth_core::config::{CursorMode, IconStyle, LayoutCell, MaterialMode, MaterialTheme, TrailStrength, WallpaperMode};
    let pass = Passphrase::new("demo-key").unwrap();
    let profile = pass.name().unwrap();
    let transfer = |source: &Config, dest: &Config| {
        let bytes = snapshot::export(source).unwrap();
        let json = std::str::from_utf8(&bytes).unwrap();
        for blocked in ["private-dir", "\"desktop_link\"", "github_pat_", "storage_root", "folder_paths", "default_project_fence_root"] {
            assert!(!json.contains(blocked), "{blocked}");
        }
        let sealed = pass.seal(&profile, &bytes).unwrap();
        assert!(!sealed.windows(9).any(|w| w == b"demo-user"));
        let decoded = pass.open(&profile, &sealed).unwrap();
        snapshot::merge(dest, &decoded).unwrap()
    };
    let mut a = Config::default();
    a.general.name = "demo-user".into();
    a.bar.material_mode = MaterialMode::Manual(MaterialTheme::TranslucentFrost);
    a.bar.prefer_frost = true;
    a.bar.icon_style = IconStyle::Jelly3D;
    a.bar.cursor = CursorMode::Frost;
    a.bar.cursor_trail = false;
    a.bar.trail_strength = TrailStrength::Subtle;
    a.bar.wallpaper = WallpaperMode::Shadow;
    a.bar.gaze = false;
    a.bar.group_apps = false;
    a.bar.app_order = vec!["ChatGPT".into(), "T3".into()];
    a.bar.drawer_groups.insert("T3".into(), "AI 软件".into());
    a.bar.drawer_groups.insert(r"X:\private-dir\app.exe".into(), "聊天".into());
    a.bar.drawer_hidden.push("/Users/private-dir/demo".into());
    a.bar.pins = Some(vec!["Gemini".into(), r"\\server\private-dir\app.lnk".into()]);
    a.bar.categories[0].apps.push("X:/private-dir/game.exe".into());
    a.bar.layouts.insert("layout".into(), vec![LayoutCell { id: "Gemini".into(), exe: r"X:\private-dir\demo.exe".into(), title: "github_pat_demo".into(), ..Default::default() }]);
    a.fences.default_project_fence_root = Some(std::env::temp_dir().join("private-dir"));
    let mut zone = crate::fences::new_zone("example");
    zone.storage_root = a.fences.default_project_fence_root.clone();
    zone.folder_paths.push("/home/private-dir".into());
    zone.display_names.insert("/home/private-dir".into(), "Demo project".into());
    zone.display_names.insert("relative".into(), "Sample".into());
    a.fences.zones.push(zone);
    let mut local = Config::default();
    local.bar.pins = Some(vec![r"Y:\private-dir\local.exe".into()]);
    local.fences.zones.push(crate::fences::new_zone("local"));
    local.fences.zones[0].id = a.fences.zones[0].id.clone();
    local.fences.zones[0].folder_paths.push(r"Y:\private-dir".into());
    local.fences.zones[0].storage_root = Some(std::env::temp_dir().join("private-dir").join("local"));
    let mut b = transfer(&a, &local);
    assert_eq!(b.general.name, a.general.name);
    assert_eq!(b.bar.pins.as_ref().unwrap(), &[r"Y:\private-dir\local.exe", "Gemini"]);
    assert_eq!(b.fences.zones[0].display_names[r"Y:\private-dir"], "Demo project");
    assert_eq!(b.fences.zones[0].display_names["relative"], "Sample");
    b.fences.zones[0].display_names.insert(r"Y:\private-dir".into(), "Updated".into());
    assert_eq!(b.fences.zones[0].storage_root, local.fences.zones[0].storage_root);
    assert_eq!(b.bar.material_mode, a.bar.material_mode);
    assert_eq!(b.bar.icon_style, a.bar.icon_style);
    assert_eq!(b.bar.cursor, a.bar.cursor);
    assert_eq!(b.bar.wallpaper, a.bar.wallpaper);
    assert_eq!(b.bar.trail_strength, a.bar.trail_strength);
    assert_eq!(b.bar.app_order, a.bar.app_order);
    assert!(b.bar.prefer_frost && !b.bar.cursor_trail && !b.bar.gaze && !b.bar.group_apps);
    assert_eq!(b.bar.drawer_groups.len(), 1);
    assert!(b.bar.layouts["layout"][0].exe.is_empty());
    b.general.name = "demo-user-2".into();
    b.bar.material_mode = MaterialMode::Manual(MaterialTheme::PorcelainWhite);
    b.bar.cursor = CursorMode::WhiteGold;
    b.bar.wallpaper = WallpaperMode::WhiteGold;
    b.bar.group_apps = true;
    b.bar.gaze = true;
    b.bar.cursor_trail = true;
    let back = transfer(&b, &a);
    assert_eq!(back.general.name, b.general.name);
    assert_eq!(back.bar.material_mode, b.bar.material_mode);
    assert_eq!(back.bar.cursor, b.bar.cursor);
    assert_eq!(back.bar.wallpaper, b.bar.wallpaper);
    assert!(back.bar.gaze && back.bar.group_apps && back.bar.cursor_trail);
    assert_eq!(back.bar.pins, a.bar.pins);
    assert_eq!(back.fences.zones[0].display_names["/home/private-dir"], "Updated");
    assert_eq!(back.fences.zones[0].storage_root, a.fences.zones[0].storage_root);
}

#[test]
fn encrypted_topologies_survive_alternating_writes_and_stale_caches() {
    use smooth_core::config::LayoutCell;
    let pass = Passphrase::new("multi-display-test").unwrap();
    let name = pass.name().unwrap();
    let round = |cfg: &Config, remote: Option<&[u8]>| {
        let bytes = snapshot::export_with_remote(cfg, remote).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("private-dir"));
        pass.open(&name, &pass.seal(&name, &bytes).unwrap()).unwrap()
    };
    let mut a = Config::default();
    let mut z = crate::fences::new_zone("Project");
    z.x = 40.;
    z.folder_paths.push(r"X:\private-dir\test".into());
    a.fences.zones.push(z);
    a.bar.layouts.insert("work".into(), vec![LayoutCell { bounds: [0., 0., 0.5, 1.], ..Default::default() }]);
    a.select_display("1x_3840x2160".into());
    let mut b = a.clone();
    b.select_display("2x_5120x1440_3440x1440@5120,0".into());
    b.fences.zones[0].x = 5200.;
    b.bar.layouts.get_mut("work").unwrap()[0].bounds[2] = 0.65;
    let first = round(&a, None);
    let second = round(&b, Some(&first));
    a.fences.zones[0].x = 50.;
    let third = round(&a, Some(&second));
    let fourth = round(&b, Some(&third));
    for cfg in [&a, &b] {
        let mut dest = cfg.clone();
        dest.fences.zones[0].x = 0.;
        dest.bar.layouts.clear();
        let restored = snapshot::merge(&dest, &fourth).unwrap();
        assert_eq!(restored.display_profile(), cfg.display_profile());
        assert_eq!(restored.profiles.len(), 1);
    }
}

#[test]
fn confirm_pass_persists_passphrase_and_resets_dirty_state() {
    let dir = temp();
    let path = dir.join(SECRET);
    let cfg = Config::default();
    let mut s = Settings { mode: Mode::Drive, folder: dir.clone(), last: "2026-12-30 21:00 · 网盘目录".into(), attempted: Some(100), ..Default::default() };
    let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
    let mut st = State::new(Config::default(), look);
    st.drafts.insert(Field::SyncPass, TextBox::new("Carey-Secret-2026"));
    st.sync.pass_dirty = true;
    st.sync.reveal = true;
    let pass = prepare_confirm(&mut st).unwrap();
    assert_eq!(pass, "Carey-Secret-2026");
    assert!(st.draft(Field::SyncPass).is_empty());
    assert!(!st.sync.pass_dirty && !st.sync.reveal);

    let (msg, plain) = run(&mut s, Command::ConfirmPass, &pass, "", &cfg, &path).unwrap();
    assert_eq!(msg, "同步口令已确认并保存");
    assert!(plain.is_none());
    assert_eq!(s.last, Settings::default().last);
    assert!(s.attempted.is_none());
    assert_eq!(Credentials::read(&path).unwrap().passphrase, "Carey-Secret-2026");

    // Re-confirming the equivalent passphrase keeps existing backup metadata intact.
    s.last = "2026-12-31 12:00 · 网盘目录".into();
    s.attempted = Some(200);
    let (same_msg, _) = run(&mut s, Command::ConfirmPass, " carey-secret-2026 ", "", &cfg, &path).unwrap();
    assert_eq!(same_msg, "同步口令已确认");
    assert_eq!(s.last, "2026-12-31 12:00 · 网盘目录");
    assert_eq!(s.attempted, Some(200));

    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn confirm_pass_mouse_paste_without_enter_takes_effect_immediately() {
    let dir = temp();
    let path = dir.join(SECRET);
    let cfg = Config::default();
    let mut s = Settings { mode: Mode::Drive, folder: dir.clone(), ..Default::default() };
    let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
    let mut st = State::new(Config::default(), look);
    // Simulate pasting via mouse/clipboard without ever pressing Enter.
    st.drafts.entry(Field::SyncPass).or_default().insert("  Pasted-Key-2026  ");
    st.sync.pass_dirty = true;
    let pass = prepare_confirm(&mut st).unwrap();
    run(&mut s, Command::ConfirmPass, &pass, "", &cfg, &path).unwrap();

    // Subsequent backup with empty draft must immediately use the persisted passphrase.
    run(&mut s, Command::Backup, "", "", &cfg, &path).unwrap();
    let expected = dir.join(Passphrase::new("pasted-key-2026").unwrap().name().unwrap());
    assert!(expected.is_file());
    let (_, restored) = run(&mut s, Command::Restore, "", "", &cfg, &path).unwrap();
    assert_eq!(restored.unwrap(), snapshot::export(&cfg).unwrap());

    fs::remove_file(expected).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn confirm_pass_rejects_empty_and_invalid_with_explicit_feedback() {
    let dir = temp();
    let path = dir.join(SECRET);
    let cfg = Config::default();
    let mut s = Settings { mode: Mode::Drive, folder: dir.clone(), ..Default::default() };
    run(&mut s, Command::ConfirmPass, "valid-pass", "", &cfg, &path).unwrap();
    let before = fs::read(&path).unwrap();

    for (bad, expected_err, expected_sub) in [
        ("", "请输入同步口令", "请输入同步口令"),
        ("   \t\r\n", "请输入同步口令", "请输入同步口令"),
        ("line1\nline2", "同步口令不能包含换行或控制字符", "口令格式无效"),
        ("bad\0null", "同步口令不能包含换行或控制字符", "口令格式无效"),
    ] {
        let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
    let mut st = State::new(Config::default(), look);
        st.drafts.insert(Field::SyncPass, TextBox::new(bad));
        let err = prepare_confirm(&mut st).unwrap_err();
        assert_eq!(err, expected_err, "{bad:?}");
        assert_eq!(st.sync.pass_feedback, expected_sub, "{bad:?}");
        assert_eq!(st.sync.saved.status, expected_err, "{bad:?}");
        // Invalid draft is preserved so the user can edit it instead of being silently cleared.
        assert_eq!(st.draft(Field::SyncPass), bad);
        assert_eq!(run(&mut s, Command::ConfirmPass, bad, "", &cfg, &path), Err(expected_err));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn pin_targets_never_leak_into_cloud_snapshot_and_survive_merge() {
    use smooth_core::config::LaunchTarget;
    let legacy = Config::parse("[bar]\npins = ['Steam']\n");
    assert!(legacy.bar.pin_targets.is_empty());

    let mut local = Config::default();
    let lnk = r"C:\Users\carey\Desktop\My Script.lnk".to_string();
    local.bar.pins = Some(vec!["Steam".into(), lnk.clone()]);
    local.bar.pin_targets.insert(
        lnk.clone(),
        LaunchTarget {
            exe: r"C:\Windows\System32\wscript.exe".into(),
            args: r#""C:\Tools\launch.vbs""#.into(),
            workdir: r"C:\Tools".into(),
            name: "My Script".into(),
        },
    );

    let exported = snapshot::export(&local).unwrap();
    let text = std::str::from_utf8(&exported).unwrap();
    assert!(!text.contains("pin_targets"), "pin_targets must never leak into cloud snapshot");
    assert!(!text.contains("launch.vbs"), "local script paths must never leak into cloud snapshot");

    let mut injected: serde_json::Value = serde_json::from_slice(&exported).unwrap();
    injected["bar"]["pin_targets"] = serde_json::json!({
        "remote.lnk": { "exe": "C:\\Remote\\app.exe", "args": "--bad", "workdir": "", "name": "Remote" }
    });
    let merged = snapshot::merge(&local, &serde_json::to_vec(&injected).unwrap()).unwrap();
    assert_eq!(merged.bar.pin_targets, local.bar.pin_targets, "local pin_targets must survive cloud merge untouched");
    assert!(!merged.bar.pin_targets.contains_key("remote.lnk"));
}

#[test]
fn fence_stack_snapshot_is_backward_compatible_and_roundtrips() {
    use smooth_core::config::{FenceMonitorStack, FenceStackSide};
    let mut modern = Config::default();
    modern.fences.enabled = true;
    modern.fences.stack_side = FenceStackSide::Right;
    let mut z = crate::fences::new_zone("同步栈分区");
    z.id = "sync-stack-1".into();
    z.stack_home = Some([48, 84, 420, 320]);
    modern.fences.zones.push(z);
    modern.fences.monitor_stacks.insert(
        "primary".into(),
        FenceMonitorStack { active: true, side: FenceStackSide::Right, expanded_id: Some("sync-stack-1".into()), order: vec!["sync-stack-1".into()] },
    );

    let exported = snapshot::export(&modern).unwrap();
    let merged = snapshot::merge(&Config::default(), &exported).unwrap();
    assert_eq!(merged.fences.stack_side, FenceStackSide::Right);
    assert_eq!(merged.fences.monitor_stacks, modern.fences.monitor_stacks);
    assert_eq!(merged.fences.zones[0].stack_home, Some([48, 84, 420, 320]));

    // Legacy snapshot missing stack_side, monitor_stacks, and stack_home merges cleanly.
    let mut legacy_val: serde_json::Value = serde_json::from_slice(&exported).unwrap();
    if let Some(fences) = legacy_val["fences"].as_object_mut() {
        fences.remove("stack_side");
        fences.remove("monitor_stacks");
    }
    if let Some(zones) = legacy_val["fences"]["zones"].as_array_mut() {
        for zone in zones {
            if let Some(obj) = zone.as_object_mut() {
                obj.remove("stack_home");
            }
        }
    }
    let legacy_merged = snapshot::merge(&Config::default(), &serde_json::to_vec(&legacy_val).unwrap()).unwrap();
    assert_eq!(legacy_merged.fences.stack_side, FenceStackSide::Left);
    assert!(legacy_merged.fences.monitor_stacks.is_empty());
    assert_eq!(legacy_merged.fences.zones[0].stack_home, None);
}
