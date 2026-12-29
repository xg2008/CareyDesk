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
fn allowlist_excludes_clipboard_credentials_and_local_state_in_both_directions() {
    let mut c = Config::default();
    c.general.name = "local-only".into();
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
    data["general"]["name"] = "injected".into();
    let mut local = Config::default();
    local.feeds.clipboard = false;
    let merged = snapshot::merge(&local, &serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(merged.general.name, local.general.name);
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
    let mut old: serde_json::Value = serde_json::from_slice(&snapshot::export(&cfg).unwrap()).unwrap();
    let bar = old["bar"].as_object_mut().unwrap();
    for key in ["material_mode", "prefer_frost", "icon_style"] {
        bar.remove(key);
    }
    old["bar"]["jelly_icons"] = false.into();
    let restored = snapshot::merge(&cfg, &serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(restored.bar.icon_style, IconStyle::Classic);
    assert_eq!(restored.bar.material_mode, cfg.bar.material_mode);
    assert!(restored.bar.prefer_frost);
}
