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
    let c = Credentials { token: token.clone(), ..Default::default() };
    c.save(&path).unwrap();
    let data = fs::read(&path).unwrap();
    assert!(!data.windows(token.len()).any(|w| w == token.as_bytes()));
    assert!(Credentials::read(&path).unwrap().token == token);
    assert!(!serde_json::to_string(&Settings::default()).unwrap().contains(&token));
    assert!(!serde_json::to_string(&Config::default()).unwrap().contains(&token));
    c.save(&path).unwrap();
    assert_ne!(fs::read(&path).unwrap(), data);
    assert!(crypto::dpapi(&data[..data.len() / 2], false).is_err());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
#[test]
fn portable_format_authenticates_profile_nonce_tag_and_ciphertext() {
    let s = Settings { account: " TEST ".into(), ..Default::default() };
    let name = s.name().unwrap();
    assert_eq!(name, "profile-9f86d081884c7d65.cdsync");
    let key = Key::derive(&crate::fences::new_zone("test").id, None).unwrap();
    let bytes = key.seal(&name, b"sample").unwrap();
    assert_ne!(key.seal(&name, b"sample").unwrap(), bytes);
    assert_eq!(key.open(&name, &bytes).unwrap(), b"sample");
    assert_eq!(key.open("other", &bytes), Err(INVALID));
    for index in [0, 8, 24, 36, 52] {
        let mut bad = bytes.clone();
        bad[index] ^= 1;
        assert_eq!(key.open(&name, &bad), Err(INVALID));
    }
    assert!(key.open(&name, &bytes[..50]).is_err());
    assert_eq!(crypto::base64(b"abc").unwrap(), "YWJj");
    assert_eq!(crypto::unbase64("YWJj\r\nZA==").unwrap(), b"abcd");
    assert_eq!(crypto::unbase64(&crypto::base64(&bytes).unwrap()).unwrap(), bytes);
}
#[test]
fn drive_roundtrip_wrong_password_cannot_overwrite_local_or_remote() {
    let dir = temp();
    let s = Settings { account: "test".into(), mode: Mode::Drive, folder: dir.clone(), ..Default::default() };
    let cfg = Config::default();
    let pass = crate::fences::new_zone("pass").id;
    let path = dir.join(SECRET);
    let remote = dir.join(s.name().unwrap());
    run(&s, Command::Backup, &pass, "", &cfg, &path).unwrap();
    let bytes = fs::read(&remote).unwrap();
    let secret = fs::read(&path).unwrap();
    for command in [Command::Restore, Command::Backup] {
        assert_eq!(run(&s, command, &format!("{pass}!"), "", &cfg, &path), Err(INVALID));
        assert_eq!(fs::read(&remote).unwrap(), bytes);
        assert_eq!(fs::read(&path).unwrap(), secret);
    }
    run(&s, Command::Daily, "", "", &cfg, &path).unwrap();
    assert_ne!(fs::read(&remote).unwrap(), bytes);
    fs::remove_file(&path).unwrap();
    let (_, result) = run(&s, Command::Restore, &pass, "", &cfg, &path).unwrap();
    assert_eq!(result.unwrap(), snapshot::export(&cfg).unwrap());
    fs::remove_file(path).unwrap();
    fs::remove_file(remote).unwrap();
    fs::remove_dir(dir).unwrap();
}
