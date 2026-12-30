use super::{crypto, Failure, Mode, Settings, INVALID};
use serde_json::{json, Value};
use smooth_platform::web;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use windows::Win32::Storage::FileSystem::GetLogicalDrives;

const DRIVE: &str = "网盘目录不可用，请检查同步盘或重新选择目录";
const GITHUB: &str = "GitHub 请求失败，请检查网络、分支和令牌权限";
const LIMIT: usize = 1 << 20;
const LARGE: &str = "配置超过 1 MiB 限制";

fn discover(custom: &Path) -> Option<PathBuf> {
    if !custom.as_os_str().is_empty() {
        return (custom.is_absolute() && custom.is_dir()).then(|| custom.into());
    }
    google_drive_root().map(|drive| drive.join("CareyDesk").join("Sync"))
}

pub(crate) fn google_drive_root() -> Option<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    for letter in b'A'..=b'Z' {
        if mask & (1 << (letter - b'A')) == 0 {
            continue;
        }
        for name in ["我的云端硬盘", "My Drive"] {
            let drive = PathBuf::from(format!("{}:\\{name}", letter as char));
            if drive.is_dir() {
                return Some(drive);
            }
        }
    }
    None
}

#[derive(Debug, PartialEq)]
pub enum Backend {
    Folder(PathBuf),
    Github(String),
}
pub fn select(mode: Mode, folder: Option<PathBuf>, repo: &str) -> Result<Backend, Failure> {
    if mode != Mode::Github {
        if let Some(path) = folder {
            return Ok(Backend::Folder(path));
        }
        if mode == Mode::Drive {
            return Err(DRIVE);
        }
    }
    let valid = |s: &str| !matches!(s, "" | "." | "..") && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c));
    if !repo.split_once('/').is_some_and(|(a, b)| valid(a) && valid(b)) {
        return Err("请检查网盘目录或填写私有仓库 owner/repo");
    }
    Ok(Backend::Github(format!("https://api.github.com/repos/{repo}")))
}

type Api = fn(&str, &str, Option<&[u8]>) -> Result<Option<Value>, Failure>;
pub struct Remote<'a> {
    backend: Backend,
    api: Api,
    token: &'a str,
    branch: &'a str,
    name: &'a str,
    sha: Option<String>,
}
impl<'a> Remote<'a> {
    pub fn new(s: &'a Settings, token: &'a str, name: &'a str) -> Result<Self, Failure> {
        Self::connect(s, token, name, Self::request)
    }
    fn connect(s: &'a Settings, token: &'a str, name: &'a str, api: Api) -> Result<Self, Failure> {
        let dir = if s.mode == Mode::Github { None } else { discover(&s.folder) };
        let backend = select(s.mode, dir, &s.repo)?;
        let remote = Self { backend, api, token, branch: &s.branch, name, sha: None };
        if let Backend::Github(url) = &remote.backend {
            if token.is_empty() || s.branch.is_empty() {
                return Err("请填写 GitHub 分支和 PAT");
            }
            let metadata = remote.api(url, None)?.ok_or(GITHUB)?;
            if metadata["private"] != true || !metadata["full_name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&s.repo)) {
                return Err("仅允许使用指定的 GitHub 私有仓库");
            }
        }
        Ok(remote)
    }
    fn api(&self, url: &str, body: Option<&[u8]>) -> Result<Option<Value>, Failure> {
        (self.api)(self.token, url, body)
    }
    fn request(token: &str, url: &str, body: Option<&[u8]>) -> Result<Option<Value>, Failure> {
        let auth = format!("Bearer {token}");
        let headers = [("Authorization", auth.as_str()), ("Accept", "application/vnd.github+json"), ("Content-Type", "application/json")];
        match web::request(if body.is_some() { "PUT" } else { "GET" }, url, &headers, body, 30_000, 2 * LIMIT) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|_| GITHUB),
            Err(e) if body.is_none() && web::missing(&e) => Ok(None),
            Err(_) => Err(GITHUB),
        }
    }
    pub fn label(&self) -> &'static str {
        match self.backend {
            Backend::Folder(_) => "网盘目录",
            Backend::Github(_) => "私有 GitHub",
        }
    }
    pub fn read(&mut self) -> Result<Option<Vec<u8>>, Failure> {
        let bytes = match &self.backend {
            Backend::Folder(dir) => {
                let mut bytes = vec![];
                match fs::File::open(dir.join(self.name)) {
                    Ok(f) => f.take((LIMIT + 1) as u64).read_to_end(&mut bytes).map_err(|_| DRIVE)?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                    Err(_) => return Err(DRIVE),
                };
                bytes
            }
            Backend::Github(base) => {
                let url = format!("{base}/contents/{}?ref={}", self.name, web::percent_encode(self.branch));
                let Some(doc) = self.api(&url, None)? else { return Ok(None) };
                if doc["type"] != "file" || doc["encoding"] != "base64" {
                    return Err(INVALID);
                }
                self.sha = Some(doc["sha"].as_str().ok_or(GITHUB)?.to_owned());
                crypto::unbase64(doc["content"].as_str().ok_or(INVALID)?)?
            }
        };
        if bytes.len() > LIMIT {
            return Err(LARGE);
        }
        Ok(Some(bytes))
    }
    pub fn write(&self, bytes: &[u8]) -> Result<(), Failure> {
        if bytes.len() > LIMIT {
            return Err(LARGE);
        }
        match &self.backend {
            Backend::Folder(dir) => {
                fs::create_dir_all(dir).map_err(|_| DRIVE)?;
                let tmp = dir.join(format!(".{}.tmp", crate::fences::new_zone("sync").id));
                let mut f = fs::File::create_new(&tmp).map_err(|_| DRIVE)?;
                let result = f.write_all(bytes).and_then(|_| f.sync_all());
                drop(f);
                if result.and_then(|_| fs::rename(&tmp, dir.join(self.name))).is_err() {
                    let _ = fs::remove_file(tmp);
                    return Err(DRIVE);
                }
            }
            Backend::Github(base) => {
                let mut body = json!({"message":"Update encrypted CareyDesk settings","branch":self.branch,"content":crypto::base64(bytes)?});
                if let Some(sha) = &self.sha {
                    body["sha"] = json!(sha)
                }
                self.api(&format!("{base}/contents/{}", self.name), Some(body.to_string().as_bytes()))?.ok_or(GITHUB)?;
            }
        }
        Ok(())
    }
}

#[test]
fn github_refuses_public_repos_and_writes_the_read_revision() {
    let s = Settings { mode: Mode::Github, repo: "org/repo".into(), branch: "private/backup".into(), ..Default::default() };
    let token = crate::fences::new_zone("fake").id;
    let name = "sync-770094be111b4ea9.cdsync";
    assert!(Remote::connect(&s, &token, name, |_, _, _| Ok(Some(json!({"private":false,"full_name":"org/repo"})))).is_err());
    let mut r = Remote::connect(&s, &token, name, |token, url, body| {
        assert!(!url.contains(token));
        match (url, body) {
            ("https://api.github.com/repos/org/repo", None) => Ok(Some(json!({"private":true,"full_name":"org/repo"}))),
            ("https://api.github.com/repos/org/repo/contents/sync-770094be111b4ea9.cdsync?ref=private%2Fbackup", None) => {
                Ok(Some(json!({"type":"file","encoding":"base64","sha":"revision","content":"YWJj"})))
            }
            ("https://api.github.com/repos/org/repo/contents/sync-770094be111b4ea9.cdsync", Some(bytes)) => {
                let doc: Value = serde_json::from_slice(bytes).unwrap();
                assert!(!doc.to_string().contains(token));
                assert_eq!(doc["sha"], "revision");
                assert_eq!(doc["branch"], "private/backup");
                assert_eq!(doc["content"], "ZGVm");
                Ok(Some(json!({})))
            }
            _ => panic!("unexpected request"),
        }
    })
    .unwrap();
    assert_eq!(r.read().unwrap().unwrap(), b"abc");
    r.write(b"def").unwrap();
}

#[test]
fn private_github_roundtrip_uses_only_encrypted_content() {
    use super::Passphrase;
    use std::cell::RefCell;
    thread_local! { static CONTENT: RefCell<Option<Value>> = const { RefCell::new(None) }; }
    let api: Api = |_, url, body| {
        if url.ends_with("/org/repo") {
            return Ok(Some(json!({"private":true,"full_name":"org/repo"})));
        }
        assert!(url.contains("/contents/sync-770094be111b4ea9.cdsync"));
        CONTENT.with(|slot| {
            if let Some(data) = body {
                let doc: Value = serde_json::from_slice(data).unwrap();
                assert_eq!(doc["branch"], "main");
                let bytes = crypto::unbase64(doc["content"].as_str().unwrap()).unwrap();
                assert!(bytes.starts_with(b"CDSYNC\0\x02"));
                slot.replace(Some(json!({"type":"file","encoding":"base64","sha":"revision","content":doc["content"]})));
                Ok(Some(json!({})))
            } else {
                Ok(slot.borrow().clone())
            }
        })
    };
    let s = Settings { mode: Mode::Github, repo: "org/repo".into(), ..Default::default() };
    let pass = Passphrase::new("test").unwrap();
    let name = pass.name().unwrap();
    let mut first = Remote::connect(&s, "mock", &name, api).unwrap();
    assert!(first.read().unwrap().is_none());
    first.write(&pass.seal(&name, b"sample").unwrap()).unwrap();
    let mut second = Remote::connect(&s, "mock", &name, api).unwrap();
    let bytes = second.read().unwrap().unwrap();
    assert_eq!(Passphrase::new(" TEST ").unwrap().open(&name, &bytes).unwrap(), b"sample");
}
