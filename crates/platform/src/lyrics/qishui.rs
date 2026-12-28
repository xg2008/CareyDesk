//! Anonymous search and public share documents. Never evaluate page JavaScript.
use super::*;

fn allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let Some((host, path)) = rest.split_once('/') else {
        return false;
    };
    match host {
        "qishui.douyin.com" => path.starts_with("s/") || path.starts_with("qishui/share/track"),
        "music.douyin.com" => path.starts_with("qishui/share/track") || path.starts_with("qishui/track/"),
        _ => false,
    }
}

pub(super) fn extract(text: &str) -> Option<&str> {
    text.match_indices("https://")
        .map(|(i, _)| text[i..].split(|c: char| c.is_whitespace() || "，。！？；、【】《》<>“”\"'（）()…".contains(c)).next().unwrap_or_default().trim_end_matches(['.', ',', '!', ';', ']']))
        .find(|s| allowed(s))
}

pub(super) fn page(http: &Source, url: &str) -> Option<String> {
    let (_, bytes) = web::get_checked(url, &[("User-Agent", AGENT), ("Accept", "text/html,application/json")], http.ms()?, LIMIT, allowed).ok()?;
    String::from_utf8(bytes).ok()
}

fn singer(v: &Value) -> Option<String> {
    ["artists", "artist", "artistName", "artist_name", "singer", "author"].iter().map(|&k| artist(&v[k])).find(|s| !s.is_empty())
}

fn title(v: &Value) -> Option<&str> {
    field(v, &["title", "trackName", "track_name", "name", "songName"])
}

pub(super) fn search(http: &Source, q: &TrackQuery) -> Option<Found> {
    // Login challenges, empty responses and unavailable public search are misses.
    let value = http.json(&format!("https://api.qishui.com/luna/pc/search/track?keyword={}&count=5&offset=0", keyword(q)), "https://music.douyin.com/", None)?;
    let list = ["/result/tracks", "/data/tracks", "/tracks", "/data/list", "/result", "/data", "/list"].iter().find_map(|p| value.pointer(p)?.as_array())?;
    let (_, track) = list
        .iter()
        .filter_map(|item| {
            let v = item.get("track").unwrap_or(item);
            let duration = number(&v["durationMs"]).or_else(|| number(&v["duration"])).map(|ms| ms / 1000.0);
            Some((score(q, title(v)?, &singer(v).unwrap_or_default(), duration)?, v))
        })
        .min_by_key(|(n, _)| -*n)?;
    if let Some(lines) = timeline(track, 0) {
        return Some(Found::Timed(lines));
    }
    let track_id = id(&track["id"]).or_else(|| id(&track["track_id"])).or_else(|| id(&track["trackId"]))?;
    let html = page(http, &format!("https://music.douyin.com/qishui/share/track?track_id={track_id}"))?;
    let song = parse(&html, Some(q))?;
    score(q, &song.title, &song.artist, None)?;
    Some(Found::Timed(song.lines))
}

pub(super) fn import(dir: &Path, html: &str, fallback: Option<&TrackQuery>) -> Result<SyncedLyrics, String> {
    let song = parse(html, fallback).ok_or("公开页面未提供可识别的曲目和同步歌词")?;
    let key = clean_track_query("Qishui", &song.title, &song.artist, 0.0).cache_key;
    let _write = CACHE_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    save_cache(dir, &key, &song).map_err(|e| e.to_string())?;
    if let Some(q) = fallback.filter(|q| q.cache_key != key) {
        save_cache(dir, &q.cache_key, &song).map_err(|e| e.to_string())?;
    }
    Ok(song)
}

fn document(script: &str) -> Option<Value> {
    let script = script.trim_start_matches('\u{feff}').trim();
    let data = if script.starts_with(['{', '[']) { script } else { script.split_once("_ROUTER_DATA").map_or(script, |(_, tail)| tail).split_once('=')?.1.trim_start() };
    // Stop at the first complete JSON value. Further JS assignments may
    // contain braces, and so may the words in the lyric itself.
    let first = |s: &str| smooth_core::JsonDeserializer::from_str(s).into_iter::<Value>().next()?.ok();
    first(data).or_else(|| first(&unescape(data)))
}

fn parse(html: &str, fallback: Option<&TrackQuery>) -> Option<SyncedLyrics> {
    let scripts = html.split("<script").skip(1).filter_map(|tag| Some(tag.split_once('>')?.1.split_once("</script>")?.0));
    std::iter::once(html).filter(|s| !s.contains("<script")).chain(scripts).filter_map(document).find_map(|data| {
        let (name, artist, lines) = find_track(&data, 0)?;
        let title = name.or_else(|| fallback.map(|q| q.title.as_str()))?;
        let artist = artist.or_else(|| fallback.map(|q| q.artist.clone())).unwrap_or_default();
        let q = clean_track_query("Qishui", title, &artist, 0.0);
        (!q.title.is_empty()).then(|| make(&q, LyricsSource::Qishui, lines))
    })
}

type Parsed<'a> = (Option<&'a str>, Option<String>, Vec<LyricLine>);

fn find_track(v: &Value, depth: u8) -> Option<Parsed<'_>> {
    if depth > 32 {
        return None;
    }
    if let Some(items) = v.as_array() {
        return items.iter().find_map(|item| find_track(item, depth + 1));
    }
    let obj = v.as_object()?;
    let meta = ["track", "trackInfo", "track_info", "music", "song"].iter().find_map(|&k| obj.get(k).filter(|m| m.is_object())).unwrap_or(v);
    let name = title(meta).or_else(|| title(v));
    let who = singer(meta).or_else(|| singer(v));
    if let Some(lines) = timeline(v, 0) {
        return Some((name, who, lines));
    }
    // The share's track can be a sibling of its lyric object. Recommendations
    // are deliberately ignored so their lyrics cannot populate this track's cache.
    for (key, child) in obj {
        if matches!(key.as_str(), "recommendations" | "recommend" | "relatedTracks" | "related_tracks") {
            continue;
        }
        if let Some((t, a, lines)) = find_track(child, depth + 1) {
            return Some((t.or(name), a.or(who), lines));
        }
    }
    None
}

fn timeline(v: &Value, depth: u8) -> Option<Vec<LyricLine>> {
    if depth > 8 {
        return None;
    }
    if let Some(raw) = v.as_str() {
        let raw = raw.trim();
        if raw.starts_with(['{', '[']) {
            if let Ok(json) = parse_json::<Value>(raw) {
                return timeline(&json, depth + 1);
            }
        }
        let lines = parse_lrc(raw);
        return (!lines.is_empty()).then_some(lines);
    }
    if let Some(rows) = v.as_array() {
        let mut lines: Vec<_> = rows
            .iter()
            .filter_map(|row| {
                let ms = ["startMs", "start_ms", "startTimeMs", "start_time_ms", "startTime"].iter().find_map(|&key| number(&row[key]))?;
                if ms > i64::MAX as f64 {
                    return None;
                }
                let text = field(row, &["text", "content", "sentence"])?;
                Some(LyricLine { time_ms: ms.round() as i64, text: text.into(), translation: field(row, &["translation", "translatedText"]).map(str::to_owned) })
            })
            .collect();
        lines.sort_by_key(|line| line.time_ms);
        return (!lines.is_empty()).then_some(lines);
    }
    ["sentences", "lrc", "lyric", "lyrics", "lyricInfo", "lyric_info", "lines", "content"].iter().find_map(|&key| timeline(v.get(key)?, depth + 1))
}
