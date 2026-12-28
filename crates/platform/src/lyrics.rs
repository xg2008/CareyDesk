//! Blocking text-only providers for the media worker. No session cookies, audio or player control.
use crate::web::{self, percent_encode as encode};
use smooth_core::lyrics::{clean_track_query, load_cache, merge_translation, parse_lrc, save_cache, LyricLine, LyricsSource, SyncedLyrics, TrackQuery};
use smooth_core::{parse_json, JsonValue as Value};
use std::path::Path;
use std::time::{Duration, Instant};

mod qishui;
#[cfg(test)]
mod tests;

const BUDGET: Duration = Duration::from_secs(4);
const LIMIT: usize = 2 << 20;
const AGENT: &str = concat!("CareyDesk/", env!("CARGO_PKG_VERSION"));
// store::save uses one temporary file per cache key. Serialize only the
// commit step, so concurrent lookups and manual imports can safely overlap.
static CACHE_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Source(Instant);
impl Source {
    fn ms(&self) -> Option<i32> {
        Some(self.0.checked_duration_since(Instant::now())?.as_millis().max(1) as i32)
    }

    fn json(&self, url: &str, referer: &str, form: Option<&str>) -> Option<Value> {
        let mut headers = vec![("User-Agent", AGENT), ("Accept", "application/json")];
        if !referer.is_empty() {
            headers.push(("Referer", referer));
        }
        if form.is_some() {
            headers.push(("Content-Type", "application/x-www-form-urlencoded"));
        }
        let bytes = web::request(if form.is_some() { "POST" } else { "GET" }, url, &headers, form.map(str::as_bytes), self.ms()?, LIMIT).ok()?;
        let raw = std::str::from_utf8(&bytes).ok()?.trim_start_matches('\u{feff}').trim();
        // Some legacy QQ endpoints wrap JSON in a callback even for format=json.
        let json = raw.strip_suffix(';').unwrap_or(raw);
        let json = json.strip_suffix(')').and_then(|s| s.split_once('(')).map_or(json, |(_, payload)| payload);
        parse_json(json).ok()
    }
}

// WinHTTP timeouts apply to individual operations. Cap the caller's wait across
// DNS, redirects, search and download together. Only the caller can write the cache.
fn bounded<T: Send + 'static>(run: impl FnOnce(Source) -> T + Send + 'static) -> Option<T> {
    let deadline = Instant::now() + BUDGET;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("lyrics".into())
        .spawn(move || {
            let _ = tx.send(run(Source(deadline)));
        })
        .ok()?;
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok()
}

enum Found {
    Timed(Vec<LyricLine>),
    Plain(String),
}

fn make(q: &TrackQuery, source: LyricsSource, lines: Vec<LyricLine>) -> SyncedLyrics {
    SyncedLyrics { title: q.title.clone(), artist: q.artist.clone(), source, lines, instrumental: false }
}

/// Call off the UI thread. Unsynced fallback text is a single multiline block at
/// zero, never cached, so a later source or a manual import can supersede it.
pub fn fetch_for_track(cache_dir: &Path, query: &TrackQuery, sources: &[LyricsSource]) -> Option<SyncedLyrics> {
    lookup_track(cache_dir, query, sources, false)
}

/// A user-requested refresh skips the initial hit but retains it if providers fail.
pub fn refetch_for_track(cache_dir: &Path, query: &TrackQuery, sources: &[LyricsSource]) -> Option<SyncedLyrics> {
    lookup_track(cache_dir, query, sources, true)
}

fn lookup_track(cache_dir: &Path, query: &TrackQuery, sources: &[LyricsSource], refresh: bool) -> Option<SyncedLyrics> {
    cascade(cache_dir, query, sources, refresh, |source| {
        let q = query.clone();
        bounded(move |http| match source {
            LyricsSource::Qishui => qishui::search(&http, &q),
            LyricsSource::Netease => netease(&http, &q),
            LyricsSource::QqMusic => qq(&http, &q),
            LyricsSource::Kugou => kugou(&http, &q),
            LyricsSource::Lrclib => lrclib(&http, &q),
        })?
    })
}

fn cascade(dir: &Path, q: &TrackQuery, sources: &[LyricsSource], refresh: bool, mut lookup: impl FnMut(LyricsSource) -> Option<Found>) -> Option<SyncedLyrics> {
    let previous = load_cache(dir, &q.cache_key);
    if !refresh && previous.is_some() {
        return previous;
    }
    if q.title.trim().is_empty() {
        return None;
    }
    let mut plain = None;
    for &source in sources {
        let response = lookup(source);
        // A manual import made during a slow search takes precedence.
        let _write = CACHE_WRITE.lock().unwrap_or_else(|e| e.into_inner());
        let current = load_cache(dir, &q.cache_key);
        if current.is_some() && current != previous {
            return current;
        }
        match response {
            Some(Found::Timed(lines)) if !lines.is_empty() => {
                let result = make(q, source, lines);
                let _ = save_cache(dir, &q.cache_key, &result);
                return Some(result);
            }
            Some(Found::Plain(text)) if plain.is_none() => {
                plain = Some(make(q, source, vec![LyricLine { time_ms: 0, text, translation: None }]));
            }
            _ => {}
        }
    }
    previous.or(plain)
}

pub fn import_lrc_text(cache_dir: &Path, query: &TrackQuery, raw_lrc: &str, source: LyricsSource) -> Result<SyncedLyrics, String> {
    let lines = parse_lrc(raw_lrc);
    if lines.is_empty() {
        return Err("未找到有效的 LRC 时间轴".into());
    }
    let lyrics = make(query, source, lines);
    let _write = CACHE_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    save_cache(cache_dir, &query.cache_key, &lyrics).map_err(|e| e.to_string())?;
    Ok(lyrics)
}

pub fn import_qishui_share_url(cache_dir: &Path, share_url: &str, fallback_query: Option<&TrackQuery>) -> Result<SyncedLyrics, String> {
    let url = qishui::extract(share_url).ok_or("未找到有效的汽水音乐分享链接")?.to_owned();
    let page = bounded(move |http| qishui::page(&http, &url)).ok_or("汽水音乐分享页请求超时")?.ok_or("无法读取汽水音乐公开分享页")?;
    qishui::import(cache_dir, &page, fallback_query)
}

fn keyword(q: &TrackQuery) -> String {
    encode(format!("{} {}", q.title, q.artist).trim())
}

fn field<'a>(v: &'a Value, names: &[&str]) -> Option<&'a str> {
    names.iter().filter_map(|&k| v[k].as_str()).map(str::trim).find(|s| !s.is_empty())
}

fn id(v: &Value) -> Option<String> {
    if let Some(n) = v.as_u64() {
        return Some(n.to_string());
    }
    let s = v.as_str()?.trim();
    (!s.is_empty()).then(|| encode(s))
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok()).filter(|n| n.is_finite() && *n >= 0.0)
}

fn artist(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(artist).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" / "),
        _ => field(v, &["name", "artistName", "artist_name", "nickname"]).unwrap_or_default().into(),
    }
}

fn folded(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Keep version qualifiers. A near duration alone cannot identify a cover or a live take.
fn score(q: &TrackQuery, title: &str, singer: &str, seconds: Option<f64>) -> Option<i32> {
    let name = folded(&q.title);
    if name.is_empty() || name != folded(title) {
        return None;
    }
    let mut rank = 0;
    if !q.artist.is_empty() && !singer.is_empty() {
        if folded(&q.artist) == folded(singer) {
            rank += 30;
        } else if q.artist.split('/').any(|a| singer.split(['/', '、', '&', ',', '，', ';', '；']).any(|b| folded(a) == folded(b))) {
            rank += 15;
        } else {
            return None;
        }
    }
    if let (Some(d), Some(s)) = (q.duration_sec, seconds.filter(|s| *s > 0.0)) {
        let diff = (f64::from(d) - s).abs();
        if diff > 8.0 {
            return None;
        }
        rank += 20 - (diff * 2.0).round() as i32;
    }
    Some(rank)
}

fn best<'a>(list: &'a Value, rank: impl Fn(&Value) -> Option<i32>) -> Option<&'a Value> {
    list.as_array()?.iter().filter_map(|v| Some((rank(v)?, v))).min_by_key(|(n, _)| -*n).map(|(_, v)| v)
}

fn bilingual(main: &str, translation: &str) -> Option<Found> {
    let lines = parse_lrc(main);
    if !lines.is_empty() {
        return Some(Found::Timed(merge_translation(lines, parse_lrc(translation))));
    }
    let text = main.trim();
    (!text.is_empty() && !text.starts_with(['[', '<', '{'])).then(|| Found::Plain(text.to_owned()))
}

fn netease(http: &Source, q: &TrackQuery) -> Option<Found> {
    const REF: &str = "https://music.163.com/";
    let search = http.json("https://music.163.com/api/search/get/web", REF, Some(&format!("s={}&type=1&limit=5&offset=0", keyword(q))))?;
    let track = best(&search["result"]["songs"], |v| {
        let artists = v.get("artists").unwrap_or(&v["ar"]);
        score(q, v["name"].as_str()?, &artist(artists), number(&v["duration"]).or_else(|| number(&v["dt"])).map(|d| d / 1000.0))
    })?;
    let id = id(&track["id"])?;
    netease_text(&http.json(&format!("https://music.163.com/api/song/lyric?id={id}&lv=1&tv=1"), REF, None)?)
}

fn netease_text(v: &Value) -> Option<Found> {
    bilingual(v["lrc"]["lyric"].as_str()?, v["tlyric"]["lyric"].as_str().unwrap_or_default())
}

fn qq(http: &Source, q: &TrackQuery) -> Option<Found> {
    const REF: &str = "https://y.qq.com/";
    let search = http.json(&format!("https://c.y.qq.com/soso/fcgi-bin/client_search_cp?format=json&t=0&p=1&n=10&w={}", keyword(q)), REF, None)?;
    let track = best(&search["data"]["song"]["list"], |v| score(q, field(v, &["songname", "name", "title"])?, &artist(&v["singer"]), number(&v["interval"])))?;
    let mid = encode(field(track, &["songmid", "mid"])?);
    qq_text(&http.json(&format!("https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={mid}&format=json&nobase64=1"), REF, None)?)
}

fn qq_text(v: &Value) -> Option<Found> {
    fn decode(raw: &str) -> String {
        let s = unescape(raw);
        base64(&s).filter(|d| !parse_lrc(d).is_empty()).map_or(s, |d| unescape(&d))
    }
    bilingual(&decode(v["lyric"].as_str()?), &decode(v["trans"].as_str().unwrap_or_default()))
}

fn kugou(http: &Source, q: &TrackQuery) -> Option<Found> {
    let dur = u64::from(q.duration_sec.unwrap_or(0)) * 1000;
    let search = http.json(&format!("https://krcs.kugou.com/search?ver=1&man=yes&client=mobi&keyword={}&duration={dur}", keyword(q)), "", None)?;
    let track = search["candidates"].as_array()?.iter().find(|v| {
        id(&v["id"]).is_some()
            && field(v, &["accesskey"]).is_some()
            && score(q, field(v, &["song", "songname", "name"]).unwrap_or(&q.title), &artist(&v["singer"]), number(&v["duration"]).map(|d| d / 1000.0)).is_some()
    })?;
    let key = encode(track["accesskey"].as_str()?);
    let id = id(&track["id"])?;
    kugou_text(&http.json(&format!("https://lyrics.kugou.com/download?ver=1&client=pc&id={id}&accesskey={key}&fmt=lrc&charset=utf8"), "", None)?)
}

fn kugou_text(v: &Value) -> Option<Found> {
    bilingual(&base64(v["content"].as_str()?)?, "")
}

fn lrclib(http: &Source, q: &TrackQuery) -> Option<Found> {
    let mut url = format!("https://lrclib.net/api/get?track_name={}&artist_name={}", encode(&q.title), encode(&q.artist));
    if let Some(d) = q.duration_sec {
        url.push_str(&format!("&duration={d}"));
    }
    let exact = http.json(&url, "", None).and_then(|v| lrclib_text(&v));
    if matches!(exact, Some(Found::Timed(_))) {
        return exact;
    }
    let list = http.json(&format!("https://lrclib.net/api/search?q={}", keyword(q)), "", None);
    let mut plain = exact;
    if let Some(Value::Array(list)) = list {
        let mut ranked: Vec<_> = list.iter().filter_map(|v| Some((score(q, v["trackName"].as_str()?, v["artistName"].as_str()?, number(&v["duration"]))?, v))).collect();
        ranked.sort_by_key(|(n, _)| -*n);
        for (_, v) in ranked {
            match lrclib_text(v) {
                Some(timed @ Found::Timed(_)) => return Some(timed),
                other if plain.is_none() => plain = other,
                _ => {}
            }
        }
    }
    plain
}

fn lrclib_text(v: &Value) -> Option<Found> {
    let lines = parse_lrc(v["syncedLyrics"].as_str().unwrap_or_default());
    if !lines.is_empty() {
        return Some(Found::Timed(lines));
    }
    Some(Found::Plain(field(v, &["plainLyrics"])?.to_owned()))
}

fn base64(raw: &str) -> Option<String> {
    let mut out = Vec::with_capacity(raw.len() / 4 * 3);
    let (mut bits, mut acc, mut pad) = (0u8, 0u16, 0usize);
    for b in raw.bytes().filter(|b| !b.is_ascii_whitespace()) {
        let digit = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                continue;
            }
            _ => return None,
        };
        if pad > 0 {
            return None;
        }
        acc = (acc << 6) | u16::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    if bits == 6 || acc != 0 || (pad != 0 && pad != usize::from(bits) / 2) {
        return None;
    }
    String::from_utf8(out).ok()
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some((head, tail)) = rest.split_once('&') {
        out.push_str(head);
        rest = tail;
        let end = tail.bytes().take(12).position(|b| b == b';');
        let decoded = end.and_then(|i| match &tail[..i] {
            "amp" => Some('&'),
            "apos" => Some('\''),
            "quot" => Some('"'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "nbsp" => Some(' '),
            s if s.starts_with("#x") || s.starts_with("#X") => char::from_u32(u32::from_str_radix(&s[2..], 16).ok()?),
            s => char::from_u32(s.strip_prefix('#')?.parse().ok()?),
        });
        if let (Some(i), Some(c)) = (end, decoded) {
            out.push(c);
            rest = &tail[i + 1..];
        } else {
            out.push('&');
        }
    }
    out.push_str(rest);
    out
}
