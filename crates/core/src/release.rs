//! New versions: what GitHub says about the newest one, and what is remembered from one run to the next.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Where releases come from.
pub const REPO: &str = "xg2008/CareyDesk";
/// The file of a release that is the program.
const FILE: &str = "CareyDesk.exe";
/// Nothing this program has a reason to be bigger than.
pub const LARGEST: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);
impl Version {
    /// Public tags accept two or three numeric components, with an optional v prefix.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        // Only display aliases are compact. Keep three-part versions distinct.
        if matches!(s, "v2.10" | "2.10") {
            return Some(Version(2, 1, 0));
        }
        if matches!(s, "v2.11" | "2.11") {
            return Some(Version(2, 1, 1));
        }
        if matches!(s, "v2.20" | "2.20") {
            return Some(Version(2, 2, 0));
        }
        if matches!(s, "v2.21" | "2.21") {
            return Some(Version(2, 2, 1));
        }
        if matches!(s, "v2.30" | "2.30") {
            return Some(Version(2, 3, 0));
        }
        if matches!(s, "v2.31" | "2.31") {
            return Some(Version(2, 3, 1));
        }
        if matches!(s, "v2.32" | "2.32") {
            return Some(Version(2, 3, 2));
        }
        if matches!(s, "2.40" | "v2.40") {
            return Some(Version(2, 4, 0));
        }
        if matches!(s, "2.41" | "v2.41") {
            return Some(Version(2, 4, 1));
        }
        if matches!(s, "2.42" | "v2.42") {
            return Some(Version(2, 4, 2));
        }
        if matches!(s, "2.43" | "v2.43") {
            return Some(Version(2, 4, 3));
        }
        let mut n = s.strip_prefix('v').unwrap_or(s).split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
        let v = Version(n.next()??, n.next()??, n.next().unwrap_or(Some(0))?);
        n.next().is_none().then_some(v)
    }
    /// The one that is running.
    pub fn own() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Head(String),
    Item(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub api: String,
    pub size: u64,
    pub sum: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tools: Option<Asset>,
    pub version: Version,
    pub notes: Vec<Note>,
    /// Where the program can be fetched, and the same for somebody who has signed in.
    pub url: String,
    pub api: String,
    pub size: u64,
    /// SHA-256 in small hexadecimal letters.
    pub sum: String,
    pub page: String,
}

pub const WALLPAPERS: &str = "CareyDesk-wallpapers.zip";
pub const WALL_LIMIT: u64 = 500_000_000;

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn asset(file: &Value, limit: u64) -> Option<Asset> {
    let asset = Asset {
        name: text(file, "name"),
        url: text(file, "browser_download_url"),
        api: text(file, "url"),
        size: file.get("size")?.as_u64()?,
        sum: text(file, "digest").to_ascii_lowercase().strip_prefix("sha256:")?.into(),
    };
    let ours = asset.url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) && asset.api.starts_with(&format!("https://api.github.com/repos/{REPO}/releases/assets/"));
    let whole = asset.sum.len() == 64 && asset.sum.bytes().all(|b| b.is_ascii_hexdigit()) && (1..=limit).contains(&asset.size);
    (ours && whole).then_some(asset)
}

// An optional pack may never relax the executable limit or prevent a shell update.
pub fn wallpaper_assets(json: &str) -> Option<(Asset, Asset)> {
    let v: Value = serde_json::from_str(json).ok()?;
    let files = v.get("assets")?.as_array()?;
    let find = |name: &str, limit| {
        let mut matching = files.iter().filter(|a| a["name"] == name);
        let result = asset(matching.next()?, limit)?;
        matching.next().is_none().then_some(result)
    };
    Some((find(WALLPAPERS, WALL_LIMIT)?, find("SHA256SUMS.txt", 65536)?))
}

/// The answer of `/repos/…/releases/latest`. A release that lacks anything needed to check the file is none.
pub fn read(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    if ["draft", "prerelease"].iter().any(|k| v.get(k).and_then(Value::as_bool).unwrap_or(false)) {
        return None;
    }
    let files = v.get("assets")?.as_array()?;
    let file = asset(files.iter().find(|a| a["name"] == FILE)?, LARGEST)?;
    let tools = match files.iter().find(|a| a["name"] == "CareyDesk-tools.zip") {
        Some(a) => Some(asset(a, LARGEST)?),
        None => None,
    };
    let page = text(&v, "html_url");
    if !page.starts_with(&format!("https://github.com/{REPO}/releases/")) {
        return None;
    }
    Some(Release { version: Version::parse(&text(&v, "tag_name"))?, notes: notes(&text(&v, "body")), url: file.url, api: file.api, size: file.size, sum: file.sum, page, tools })
}

/// The Markdown of a release as plain lines.
fn notes(md: &str) -> Vec<Note> {
    let mut v: Vec<Note> = vec![];
    // Whether the next line still belongs to the last one.
    let mut on = false;
    for l in md.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("<!--") {
            on = false;
        } else if l.starts_with('#') {
            v.push(Note::Head(plain(l.trim_start_matches('#'))));
            on = false;
        } else if let Some(t) = l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            v.push(Note::Item(plain(t)));
            on = true;
        } else if let (true, Some(Note::Item(t) | Note::Text(t))) = (on, v.last_mut()) {
            *t = format!("{t} {}", plain(l));
        } else {
            v.push(Note::Text(plain(l)));
            on = true;
        }
    }
    v.retain(|n| !matches!(n, Note::Head(t) | Note::Item(t) | Note::Text(t) if t.is_empty()));
    v.truncate(60);
    v
}
/// Without the signs that make words bold, and with links reduced to their words.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some((b, c)) = rest[a..].find("](").and_then(|b| Some((a + b, a + b + rest[a + b..].find(')')?))) else { break };
        out += &rest[..a];
        out += &rest[a + 1..b];
        rest = &rest[c + 1..];
    }
    out += rest;
    out.replace("**", "").replace('`', "").trim().chars().take(400).collect()
}

/// Kept in `update.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The version that ran last.
    pub ran: String,
    /// The newest one the user was told about.
    pub told: String,
    /// One that did not start and was taken back.
    pub failed: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Updated,
    Failed(String),
}
impl Memory {
    /// Called once at every start: is there something to say about the version now running?
    pub fn begin(&mut self, own: Version) -> Option<News> {
        let was = Version::parse(&std::mem::replace(&mut self.ran, own.to_string()));
        match std::mem::take(&mut self.failed) {
            f if !f.is_empty() => Some(News::Failed(f)),
            _ => was.filter(|w| *w < own).map(|_| News::Updated),
        }
    }
    /// Whether this version is still news. It is only once.
    pub fn tell(&mut self, v: Version) -> bool {
        let new = Version::parse(&self.told).is_none_or(|t| t < v);
        if new {
            self.told = v.to_string();
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(change: impl Fn(&mut Value)) -> Option<Release> {
        let mut v = serde_json::json!({
            "tag_name": "v0.3.0", "draft": false, "prerelease": false, "html_url": "https://github.com/xg2008/CareyDesk/releases/tag/v0.3.0",
            "body": "## New\r\n\r\n- **Updates** from the [program](https://x.y/z) itself,\r\n  with `notes`\r\n* Second\r\n\r\nThanks!\r\n",
            "assets": [{
                "name": "CareyDesk.exe", "size": 3000000, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": "https://api.github.com/repos/xg2008/CareyDesk/releases/assets/1",
                "browser_download_url": "https://github.com/xg2008/CareyDesk/releases/download/v0.3.0/CareyDesk.exe",
            }],
        });
        change(&mut v);
        read(&v.to_string())
    }

    #[test]
    fn optional_wallpapers_have_separate_limits_and_require_both_digests() {
        let mut assets = vec![];
        for (name, size) in [(WALLPAPERS, 250_000_000), ("SHA256SUMS.txt", 400)] {
            assets.push(serde_json::json!({"name":name,"size":size,"digest":format!("sha256:{}","f".repeat(64)),
                "url": format!("https://api.github.com/repos/{REPO}/releases/assets/1"),
                "browser_download_url":format!("https://github.com/{REPO}/releases/download/v2.4.0/{name}")}));
        }
        let mut v = serde_json::json!({"assets":assets});
        assert!(wallpaper_assets(&v.to_string()).is_some());
        assert!(asset(&v["assets"][0], LARGEST).is_none());
        for (index, field, bad) in [(0, "size", serde_json::json!(WALL_LIMIT + 1)), (1, "size", serde_json::json!(65537)), (0, "url", "https://invalid".into()), (1, "digest", "".into())] {
            let mut broken = v.clone();
            broken["assets"][index][field] = bad;
            assert!(wallpaper_assets(&broken.to_string()).is_none());
        }
        v["assets"].as_array_mut().unwrap().pop();
        assert!(wallpaper_assets(&v.to_string()).is_none());
    }
    #[test]
    fn public_version() {
        let Version(major, minor, patch) = Version::own();
        assert_eq!(crate::DISPLAY_VERSION, format!("{major}.{minor}{patch}"));
        assert!(answer(|v| v["assets"][0]["name"] = "CareyDesk_v1.01_Setup.exe".into()).is_none());
    }
    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("v0.2.10"), Some(Version(0, 2, 10)));
        assert!(v("0.2.10") > v("0.2.9") && v("1.0.0") > v("0.99.99"));
        for (tag, expected) in [("v1.01", Version(1, 1, 0)), ("v2.00", Version(2, 0, 0)), ("v2.1", Version(2, 1, 0)), ("1.0.1", Version(1, 0, 1))] {
            assert_eq!(v(tag), Some(expected));
        }
        assert!(v("v2.10.0") > v("2.9.99") && v("2.00") == v("v2.0.0") && v("v2.1") < v("2.1.1"));
        for bad in ["", "v", "1", "1.", ".1", "1.2.", "1.2-rc", "v2.0-beta", "vv1.0", "1.2.3.4", "0.3.0-beta", "1.+2.3", "1.2.99999999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(Version::own().to_string(), env!("CARGO_PKG_VERSION"));
    }
    #[test]
    fn upgrade_from_2_00_with_both_public_tags() {
        for tag in ["v2.10", "v2.1.0"] {
            let release = answer(|v| v["tag_name"] = tag.into()).unwrap();
            assert_eq!(release.version, Version(2, 1, 0));
            assert!(release.version > Version::parse("2.0.0").unwrap());
            assert_eq!(Version::parse("2.10"), Some(release.version));
            assert!(release.version < Version::parse("2.1.1").unwrap());
        }
    }
    #[test]
    fn upgrade_from_2_10_recognizes_the_patch_release() {
        for tag in ["v2.11", "v2.1.1"] {
            let release = answer(|v| v["tag_name"] = tag.into()).unwrap();
            assert_eq!(release.version, Version(2, 1, 1));
            assert!(release.version > Version::parse("2.1.0").unwrap());
            assert_eq!(Version::parse("2.11"), Some(release.version));
        }
        assert!(Version::parse("v2.2.0") > Version::parse("2.1.1"));
        assert_eq!(Version::parse("v2.21"), Version::parse("2.2.1"));
        assert_eq!(Version::parse("v2.2.0"), Version::parse("v2.20"));
        assert_eq!(Version::parse("v2.41"), Version::parse("2.4.1"));
        assert!(Version::parse("v2.4.1") > Version::parse("v2.4.0"));
        assert_eq!(Version::parse("v2.42"), Version::parse("2.4.2"));
        assert!(Version::parse("v2.4.2") > Version::parse("v2.4.1"));
        assert_eq!(Version::parse("v2.43"), Version::parse("2.4.3"));
        assert!(Version::parse("v2.4.3") > Version::parse("v2.4.2"));
        assert_eq!(Version::parse("2.11.0"), Some(Version(2, 11, 0)));
    }
    #[test]
    fn optional_tools_are_verified_like_the_executable() {
        assert!(answer(|_| {}).unwrap().tools.is_none());
        let with = |v: &mut Value| {
            let mut tool = v["assets"][0].clone();
            tool["name"] = "CareyDesk-tools.zip".into();
            tool["browser_download_url"] = format!("https://github.com/{REPO}/releases/download/v2.1/CareyDesk-tools.zip").into();
            v["assets"].as_array_mut().unwrap().push(tool);
        };
        let tool = answer(with).unwrap().tools.unwrap();
        assert_eq!(tool.name, "CareyDesk-tools.zip");
        assert_eq!(tool.size, 3_000_000);
        assert!(tool.sum.starts_with("ba7816bf"));
        for (k, val) in [
            ("size", Value::from(0)),
            ("size", (LARGEST + 1).into()),
            ("digest", "sha256:no".into()),
            ("url", "https://api.github.com/repos/other/repo/releases/assets/1".into()),
            ("browser_download_url", "https://example.org/tools.zip".into()),
        ] {
            assert!(answer(|v| {
                with(v);
                v["assets"][1][k] = val.clone();
            })
            .is_none());
        }
    }
    #[test]
    fn a_release() {
        let r = answer(|_| {}).unwrap();
        assert_eq!((r.version, r.size), (Version(0, 3, 0), 3_000_000));
        assert!(r.sum.starts_with("ba7816bf"));
        assert_eq!(r.notes, [Note::Head("New".into()), Note::Item("Updates from the program itself, with notes".into()), Note::Item("Second".into()), Note::Text("Thanks!".into())]);
    }
    /// Whatever cannot be checked, or comes from somewhere else, is not offered.
    #[test]
    fn not_a_release() {
        assert_eq!(answer(|v| v["prerelease"] = true.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["name"] = "smooth-arm64.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = Value::Null), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = "sha256:12".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["size"] = (1u64 << 40).into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/xg2008/CareyDesk-shell/releases/download/v0.3.0/CareyDesk.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "http://github.com/xg2008/CareyDesk/releases/download/v0.3.0/CareyDesk.exe".into()), None);
        assert_eq!(read(r#"{"message": "Not Found"}"#), None);
    }
    #[test]
    fn told_once() {
        let mut m = Memory::default();
        assert!(m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 2, 9)) && m.tell(Version(0, 3, 1)));
    }
    #[test]
    fn after_an_update() {
        let mut m = Memory::default();
        // The very first start is no update.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        assert_eq!(m.begin(Version(0, 3, 0)), Some(News::Updated));
        assert_eq!(m.begin(Version(0, 3, 0)), None);
        // Back to an old one by hand.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        m.failed = "0.3.1".into();
        assert_eq!(m.begin(Version(0, 2, 0)), Some(News::Failed("0.3.1".into())));
        assert_eq!(m.begin(Version(0, 2, 0)), None);
    }
}
