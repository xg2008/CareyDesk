//! Source-independent synchronized lyrics. All times are milliseconds, except SMTC duration.
pub use crate::config::LyricsSource;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    pub time_ms: i64,
    pub text: String,
    pub translation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedLyrics {
    pub source: LyricsSource,
    pub title: String,
    pub artist: String,
    /// Sorted by start time, including when read back from an imported cache entry.
    pub lines: Vec<LyricLine>,
    pub instrumental: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackQuery {
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<u32>,
    pub cache_key: String,
    pub is_qishui: bool,
}

impl SyncedLyrics {
    /// A positive correction advances the display. For simultaneous starts, use the last line.
    pub fn active_index(&self, position_ms: i64, offset_ms: i32) -> Option<usize> {
        let now = position_ms.saturating_add(i64::from(offset_ms));
        self.lines.partition_point(|line| line.time_ms <= now).checked_sub(1)
    }

    /// Borrow a clipped range including the current line, without allocating on each frame.
    pub fn window(&self, idx: usize, before: usize, after: usize) -> &[LyricLine] {
        if idx >= self.lines.len() {
            return &[];
        }
        &self.lines[idx.saturating_sub(before)..self.lines.len().min(idx.saturating_add(after).saturating_add(1))]
    }
}

fn timestamp(tag: &str) -> Option<i64> {
    let (minutes, rest) = tag.split_once(':')?;
    let (seconds, ms) = match rest.split_once('.') {
        Some((s, fraction)) if (1..=3).contains(&fraction.len()) && fraction.bytes().all(|b| b.is_ascii_digit()) => (s, fraction.parse::<i64>().ok()? * 10_i64.pow(3 - fraction.len() as u32)),
        Some(_) => return None,
        None => (rest, 0),
    };
    if !minutes.bytes().all(|b| b.is_ascii_digit()) || seconds.len() != 2 || !seconds.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let sec = seconds.parse::<i64>().ok()?;
    if sec >= 60 {
        return None;
    }
    minutes.parse::<i64>().ok()?.checked_mul(60_000)?.checked_add(sec * 1000 + ms)
}

/// LRC offsets apply to the whole file, even when placed after the last timed line.
/// Positive offsets advance playback of the text, as in `active_index`.
pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    let mut offset = 0i64;
    let mut starts = Vec::new();
    for row in raw.trim_start_matches('\u{feff}').lines() {
        let mut text = row.trim();
        starts.clear();
        while let Some((tag, rest)) = text.strip_prefix('[').and_then(|s| s.split_once(']')) {
            if let Some(time) = timestamp(tag) {
                starts.push(time);
            } else if let Some((name, value)) = tag.split_once(':') {
                if name.trim().eq_ignore_ascii_case("offset") {
                    if let Ok(ms) = value.trim().parse() {
                        offset = ms;
                    }
                } else if !starts.is_empty() {
                    break;
                }
            } else {
                break;
            }
            text = rest.trim_start();
        }
        if !text.is_empty() {
            lines.extend(starts.iter().map(|&time_ms| LyricLine { time_ms, text: text.into(), translation: None }));
        }
    }
    for line in &mut lines {
        line.time_ms = line.time_ms.saturating_sub(offset);
    }
    lines.sort_by_key(|line| line.time_ms);
    lines
}

/// Match each translation once, keeping the closest candidate when two target the same line.
pub fn merge_translation(mut main: Vec<LyricLine>, trans: Vec<LyricLine>) -> Vec<LyricLine> {
    main.sort_by_key(|line| line.time_ms);
    let mut distances = vec![401; main.len()];
    for translation in trans {
        if translation.text.trim().is_empty() {
            continue;
        }
        let time = translation.time_ms;
        let at = main.partition_point(|line| line.time_ms < time);
        let nearest = (at.saturating_sub(1)..main.len().min(at + 1)).min_by_key(|&i| main[i].time_ms.abs_diff(time));
        if let Some(i) = nearest {
            let distance = main[i].time_ms.abs_diff(time);
            if distance < distances[i] {
                distances[i] = distance;
                main[i].translation = Some(translation.text);
            }
        }
    }
    main
}

fn compact(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_service(name: &str) -> bool {
    matches!(
        name.trim().to_lowercase().as_str(),
        "汽水音乐"
            | "汽水"
            | "sodamusic"
            | "soda music"
            | "qishui"
            | "qishui music"
            | "luna"
            | "网易云音乐"
            | "网易云"
            | "netease cloud music"
            | "qq音乐"
            | "qq 音乐"
            | "qq music"
            | "qqmusic"
            | "酷狗音乐"
            | "酷狗"
            | "kugou"
            | "kugou music"
            | "spotify"
            | "spotify web player"
            | "youtube"
            | "youtube music"
            | "哔哩哔哩"
            | "bilibili"
            | "google chrome"
            | "microsoft edge"
            | "mozilla firefox"
    )
}

fn strip_service(mut s: &str) -> &str {
    while let Some((head, tail)) = s.rsplit_once(['-', '|', '｜', '–', '—', '·', '•', '_']) {
        if !is_service(tail) {
            break;
        }
        s = head.trim_end();
    }
    s
}

fn artists(s: &str) -> String {
    strip_service(s).replace(['、', '，', '；', ';', ',', '／', '&'], "/").split('/').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" / ")
}

/// Prefer the explicit SMTC artist. A browser may expose just the page title, in which case
/// use the player's usual order. Preserve version labels like "(Live)" and hyphenated names.
pub fn clean_track_query(app: &str, title: &str, artist: &str, duration: f64) -> TrackQuery {
    let app = app.to_lowercase();
    let original = compact(title);
    let bare = strip_service(&original);
    let services = original[bare.len()..].to_lowercase();
    let from = |id: &str| app.contains(id) || services.contains(id);
    let is_qishui = ["sodamusic", "soda music", "qishui", "luna", "汽水音乐"].into_iter().any(from);
    let mut title = compact(&bare.replace(['–', '—', '｜', '|', '•'], " - ").replace(" · ", " - "));
    let mut artist = artists(&compact(artist));
    if is_service(&artist) || matches!(artist.to_lowercase().as_str(), "unknown artist" | "未知歌手" | "未知艺术家") {
        artist.clear();
    }
    if !artist.is_empty() {
        let expected = artist.to_lowercase();
        if let Some((_, rest)) = title.split_once(" - ").filter(|(a, _)| artists(a).to_lowercase() == expected) {
            title = rest.to_owned();
        } else if let Some((name, _)) = title.rsplit_once(" - ").filter(|(_, a)| artists(a).to_lowercase() == expected) {
            title = name.to_owned();
        }
    } else if let Some((first, second)) = title.split_once(" - ") {
        let artist_first = ["spotify", "kugou", "酷狗", "youtube"].into_iter().any(from);
        let (name, singer) = if artist_first { (second, first) } else { (first, second) };
        artist = artists(singer);
        title = name.to_owned();
    }
    let seconds = duration.round();
    let duration_sec = (1.0..=u32::MAX as f64).contains(&seconds).then_some(seconds as u32);
    // Duration often arrives late and can vary by a second between players. Keep it out of the key.
    let key_part = |s: &str| s.to_lowercase().replace('%', "%25").replace('|', "%7c");
    let cache_key = format!("{}|{}", key_part(&title), key_part(&artist));
    TrackQuery { title, artist, duration_sec, cache_key, is_qishui }
}

// Never interpret a track title as part of a path. FNV-1a gives a stable, short filename;
// verify the original key on read so even a collision cannot display another track.
fn cache_path(dir: &Path, key: &str) -> PathBuf {
    let id = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    dir.join(format!("lyrics-{id:016x}.json"))
}

/// A missing, damaged or unrelated cache entry is a miss. No network or retry delays.
pub fn load_cache(dir: &Path, cache_key: &str) -> Option<SyncedLyrics> {
    let bytes = std::fs::read(cache_path(dir, cache_key)).ok()?;
    let (key, mut lyrics): (String, SyncedLyrics) = serde_json::from_slice(&bytes).ok()?;
    if key != cache_key {
        return None;
    }
    lyrics.lines.sort_by_key(|line| line.time_ms);
    Some(lyrics)
}

/// Save resolved lyrics (including a manual Qishui share import) under the playing track's key.
pub fn save_cache(dir: &Path, cache_key: &str, lyrics: &SyncedLyrics) -> std::io::Result<()> {
    crate::store::save(&cache_path(dir, cache_key), &(cache_key, lyrics))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(raw: &str) -> SyncedLyrics {
        SyncedLyrics { source: LyricsSource::Qishui, title: "Demo".into(), artist: "甲".into(), lines: parse_lrc(raw), instrumental: false }
    }

    #[test]
    fn timestamps_and_file_wide_offset() {
        let lines = parse_lrc("\u{feff}[ar:甲]\r\n[ti:Demo]\n[00:12.34][01:20.00] 甲 \n[00:03.005]乙\n[00:08]丙\n[offset:+125]");
        assert_eq!(lines.iter().map(|l| (l.time_ms, l.text.as_str())).collect::<Vec<_>>(), [(2880, "乙"), (7875, "丙"), (12215, "甲"), (79875, "甲")]);
        assert!(lines.iter().all(|l| l.translation.is_none()));
        assert_eq!(parse_lrc("[OFFSET: -250]\n[00:00.1]a")[0].time_ms, 350);
        assert_eq!(parse_lrc("[offset:100]\n[00:00]a")[0].time_ms, -100);
    }

    #[test]
    fn malformed_tags_and_empty_lines_are_safe() {
        assert!(parse_lrc("text\n[ar:artist]\n[offset:??]\n[01:60]bad\n[00:99.000]bad\n[00:02]\n[00:01.2345]bad\n[99999999999999999:00]bad\n[00:一]bad").is_empty());
        assert_eq!(parse_lrc("[00:01][chorus] test")[0].text, "[chorus] test");
        assert_eq!(parse_lrc("[offset:-9223372036854775808]\n[00:01]x")[0].time_ms, i64::MAX);
    }

    #[test]
    fn translation_uses_nearest_with_inclusive_tolerance() {
        let main = parse_lrc("[00:01]a\n[00:02]b\n[00:02.30]c\n[00:04]d\n[00:05]e");
        let trans = parse_lrc("[00:00.600]A\n[00:02.240]C1\n[00:02.310]C2\n[00:04.401]D\n[00:05.400]E");
        let merged = merge_translation(main, trans.clone());
        assert_eq!(merged.iter().map(|l| l.translation.as_deref()).collect::<Vec<_>>(), [Some("A"), None, Some("C2"), None, Some("E")]);
        assert!(merge_translation(vec![], trans).is_empty());
    }

    #[test]
    fn seeking_offsets_and_clipped_windows() {
        let s = song("[00:01]a\n[00:02]b\n[00:02]c\n[00:03]d");
        assert_eq!(s.active_index(999, 0), None);
        assert_eq!(s.active_index(999, 1), Some(0));
        assert_eq!(s.active_index(2000, 0), Some(2));
        assert_eq!(s.active_index(2000, -1), Some(0));
        assert_eq!(s.active_index(i64::MAX, 1), Some(3));
        assert_eq!(song("").active_index(10, 0), None);
        assert_eq!(s.window(0, 5, 1), &s.lines[..2]);
        assert_eq!(s.window(2, 1, 1), &s.lines[1..]);
        assert_eq!(s.window(3, 0, usize::MAX), &s.lines[3..]);
        assert!(s.window(usize::MAX, 2, 2).is_empty());
    }

    #[test]
    fn qishui_aliases_and_cross_player_keys() {
        let expected = clean_track_query("cloudmusic.exe", "Demo (Live) - 网易云音乐", "甲 / 乙", 0.0);
        assert!(!expected.is_qishui && expected.duration_sec.is_none());
        for app in ["SodaMusic.exe", "QISHUI", "com.luna.music", "汽水音乐"] {
            let q = clean_track_query(app, "  DEMO   (Live)  —  甲、乙 - 汽水音乐", "", 184.6);
            assert!(q.is_qishui);
            assert_eq!((q.title.as_str(), q.artist.as_str(), q.duration_sec), ("DEMO (Live)", "甲 / 乙", Some(185)));
            assert_eq!(q.cache_key, expected.cache_key);
        }
        assert!(clean_track_query("chrome.exe", "Demo - 汽水音乐 - Google Chrome", "甲", 0.0).is_qishui);
        assert_ne!(expected.cache_key, clean_track_query("Qishui", "Demo", "甲/乙", 185.0).cache_key);
    }

    #[test]
    fn cleans_browser_and_player_metadata() {
        for (app, title, artist) in [
            ("chrome.exe", "A-B - Demo - YouTube - Google Chrome", ""),
            ("Spotify.exe", "A-B – Demo", ""),
            ("Kugou", "A-B - Demo - 酷狗音乐", "未知歌手"),
            ("QQMusic", "Demo | A-B - QQ音乐", ""),
            ("msedge", "Demo - A-B - 网易云音乐 - Microsoft Edge", "A-B"),
            ("SodaMusic", "A-B - Demo", "A-B"),
        ] {
            let q = clean_track_query(app, title, artist, f64::NAN);
            assert_eq!((q.title.as_str(), q.artist.as_str(), q.duration_sec), ("Demo", "A-B", None), "{app}");
        }
        assert_eq!(clean_track_query("", "One - Two", "Artist", -1.0).title, "One - Two");
    }

    #[test]
    fn cache_persists_imports_and_rejects_corruption_and_wrong_keys() {
        let dir = std::env::temp_dir().join(format!("careydesk-lyrics-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let key = "../a\\b:<>|?*";
        let path = cache_path(&dir, key);
        assert_eq!(path.parent(), Some(dir.as_path()));
        assert!(load_cache(&dir, key).is_none());
        let mut s = song("[00:01]甲\n[00:02]乙");
        s.lines[0].translation = Some("A".into());
        save_cache(&dir, key, &s).unwrap();
        assert_eq!(load_cache(&dir, key), Some(s.clone()));
        s.lines.clear();
        s.instrumental = true;
        save_cache(&dir, key, &s).unwrap();
        assert_eq!(load_cache(&dir, key), Some(s.clone()));
        crate::store::save(&path, &("other", s)).unwrap();
        assert!(load_cache(&dir, key).is_none());
        std::fs::write(&path, b"{").unwrap();
        assert!(load_cache(&dir, key).is_none());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
