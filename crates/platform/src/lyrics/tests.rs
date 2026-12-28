use super::*;
use LyricsSource::*;

fn json(raw: &str) -> Value {
    parse_json(raw).unwrap()
}
fn timed(found: Option<Found>) -> Vec<LyricLine> {
    let Some(Found::Timed(lines)) = found else { panic!("expected timed lines") };
    lines
}
fn temp_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("careydesk-platform-lyrics-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()))
}
fn query() -> TrackQuery {
    clean_track_query("SodaMusic", "示例 - 甲 - 汽水音乐", "", 180.0)
}

#[test]
fn base64_padding_whitespace_and_invalid_input() {
    for (input, output) in [(" Zg==\n", "f"), ("Zm8=", "fo"), ("Zm8", "fo"), ("Zm9v", "foo"), ("55Sy", "甲")] {
        assert_eq!(base64(input).as_deref(), Some(output));
    }
    for bad in ["Z", "=Zg", "Zg=", "Zm9v=", "Z?g=", "//8=", "Zh=="] {
        assert!(base64(bad).is_none(), "{bad}");
    }
}

#[test]
fn entities_decode_once() {
    assert_eq!(unescape("&apos;&quot;&amp;&lt;&#62;&#x7532;&#39;&amp;lt;&unknown; &"), "'\"&<>甲'&lt;&unknown; &");
}

#[test]
fn share_text_only_accepts_qishui_hosts() {
    let url = "https://qishui.douyin.com/s/ab-C12/";
    assert_eq!(qishui::extract(&format!("复制 {url}，打开汽水音乐")), Some(url));
    let long = "https://music.douyin.com/qishui/share/track?track_id=123&from=copy";
    assert_eq!(qishui::extract(&format!("https://example.invalid/ “{long}”")), Some(long));
    for bad in ["http://qishui.douyin.com/s/x", "https://qishui.douyin.com@localhost/s/a", "https://music.douyin.com.evil.test/qishui/share/track?track_id=42"] {
        assert_eq!(qishui::extract(bad), None);
    }
}

#[test]
fn router_sentences_sorted_and_saved_under_both_keys() {
    let dir = temp_dir();
    let html = r#"<html><script>var a = {};</script><script nonce="123">
        window._ROUTER_DATA = {"loaderData":{"share":{"track":{"name":"样本","artists":[{"name":"乙"},{"name":"丙"}]},
            "lyric":{"sentences":[{"startMs":"2200","text":"B"},{"startMs":1200,"text":"A"},{"startMs":-3,"text":"bad"},{"text":"untimed"}]}}}};
        window.other = {"dummy":true};</script></html>"#;
    let q = query();
    let song = qishui::import(&dir, html, Some(&q)).unwrap();
    assert_eq!(song.source, Qishui);
    assert_eq!((&*song.title, &*song.artist), ("样本", "乙 / 丙"));
    assert_eq!(song.lines, parse_lrc("[00:01.2]A\n[00:02.2]B"));
    let own = clean_track_query("Qishui", "样本", "乙、丙", 0.0);
    for key in [&q.cache_key, &own.cache_key] {
        assert_eq!(load_cache(&dir, key).as_ref(), Some(&song));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn embedded_lrc_and_missing_metadata() {
    let dir = temp_dir();
    let page = r#"<script type="application/json">{"lyric":"{\"lrc\":\"[00:01]Demo\"}"}</script>"#;
    assert!(qishui::import(&dir, page, None).is_err());
    assert!(qishui::import(&dir, "<html>login</html>", Some(&query())).is_err());
    let song = qishui::import(&dir, page, Some(&query())).unwrap();
    assert_eq!(song.lines, parse_lrc("[00:01]Demo"));
    assert_eq!(song.title, "示例");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn netease_bilingual_nearest_time() {
    let lines = timed(netease_text(&json(r#"{"lrc":{"lyric":"[00:01.01]A\n[00:02]B"},"tlyric":{"lyric":"[00:01]甲"}}"#)));
    assert_eq!(lines[0].translation.as_deref(), Some("甲"));
    assert_eq!(lines[1].translation, None);
}

#[test]
fn qq_plain_and_encoded_translations() {
    let lines = timed(qq_text(&json(r#"{"lyric":"WzAwOjAxLjIwXeekuuS+iyAmYW1wOyBB","trans":"&#91;00:01.2&#93;&apos;A&quot;"}"#)));
    assert_eq!(&lines[0].text, "示例 & A");
    assert_eq!(lines[0].translation.as_deref(), Some("'A\""));
    assert_eq!(timed(qq_text(&json(r#"{"lyric":"[00:01]a &amp; b"}"#)))[0].text, "a & b");
}

#[test]
fn kugou_encoded_content() {
    let lines = timed(kugou_text(&json(r#"{"content":"WzAwOjAxLjIwXeekuuS+iyAmYW1wOyBB"}"#)));
    assert_eq!(lines, parse_lrc("[00:01.20]示例 &amp; A"));
    assert!(kugou_text(&json(r#"{"content":"invalid!"}"#)).is_none());
}

#[test]
fn lrclib_prefers_synced() {
    let lines = timed(lrclib_text(&json(r#"{"plainLyrics":"B","syncedLyrics":"[00:01]A"}"#)));
    assert_eq!(lines[0].text, "A");
    assert!(matches!(lrclib_text(&json(r#"{"plainLyrics":"B","syncedLyrics":null}"#)),Some(Found::Plain(s)) if s=="B"));
}

#[test]
fn match_title_artist_version_duration() {
    let q = query();
    let candidates = json(r#"[{"t":"示例","a":"甲","d":186},{"t":"示例","a":"乙","d":180},{"t":"示例(Live)","a":"甲","d":180},{"t":"示例","a":"甲","d":181}]"#);
    assert_eq!(best(&candidates, |v| score(&q, v["t"].as_str()?, v["a"].as_str()?, number(&v["d"]))), Some(&candidates[3]));
    assert!(score(&q, "示例", "甲", Some(190.0)).is_none());
}

#[test]
fn cache_priority_cascade_and_manual_override() {
    let dir = temp_dir();
    let q = query();
    let mut visited = Vec::new();
    let song = cascade(&dir, &q, LyricsSource::ALL, false, |source| {
        visited.push(source);
        match source {
            Qishui => None,
            Netease => Some(Found::Plain("plain".into())),
            _ => Some(Found::Timed(parse_lrc("[00:01]timed"))),
        }
    })
    .unwrap();
    assert_eq!(visited, [Qishui, Netease, QqMusic]);
    assert_eq!(song.source, QqMusic);
    assert_eq!(cascade(&dir, &q, LyricsSource::ALL, false, |_| panic!("cache miss")), Some(song));
    assert!(import_lrc_text(&dir, &q, "no timestamps", Kugou).is_err());
    let manual = import_lrc_text(&dir, &q, "[00:03]manual", Kugou).unwrap();
    assert_eq!(fetch_for_track(&dir, &q, &[]), Some(manual));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn plain_fallback_does_not_poison_cache() {
    let dir = temp_dir();
    let song = cascade(&dir, &query(), &[Lrclib], false, |_| Some(Found::Plain("first\nsecond".into()))).unwrap();
    assert_eq!(song.lines[0].text, "first\nsecond");
    assert!(!dir.exists());
}

#[test]
fn manual_import_wins_during_source_lookup() {
    let dir = temp_dir();
    let q = query();
    let song = cascade(&dir, &q, &[Netease], false, |_| {
        import_lrc_text(&dir, &q, "[00:01]manual", Qishui).unwrap();
        Some(Found::Timed(parse_lrc("[00:01]online")))
    })
    .unwrap();
    assert_eq!(song.source, Qishui);
    assert_eq!(load_cache(&dir, &q.cache_key), Some(song));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn forced_lookup_replaces_only_on_success() {
    let dir = temp_dir();
    let q = query();
    let old = import_lrc_text(&dir, &q, "[00:00]old", Lrclib).unwrap();
    assert_eq!(cascade(&dir, &q, &[Netease], true, |_| None), Some(old));
    let fresh = cascade(&dir, &q, &[Netease], true, |_| Some(Found::Timed(parse_lrc("[00:01]new")))).unwrap();
    assert_eq!(fresh.source, Netease);
    assert_eq!(load_cache(&dir, &q.cache_key), Some(fresh));
    std::fs::remove_dir_all(dir).unwrap();
}
