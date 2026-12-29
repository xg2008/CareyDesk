//! Per-machine sync settings and credentials are deliberately outside Config.
mod backend;
mod crypto;
mod snapshot;
#[cfg(test)]
mod tests;

use crate::{
    app::{file, App},
    jobs::Msg,
    state::{Field, State},
    views::topic,
};
use crypto::Key;
use serde::{Deserialize, Serialize};
use smooth_core::{
    config::Config,
    date::{Date, DAY},
    edit::TextBox,
    store,
};
use smooth_platform::util;
use std::{
    fs,
    path::{Path, PathBuf},
};

type Failure = &'static str;
const INVALID: &str = "口令错误或文件损坏";
pub const SECRET: &str = "sync-secret.dat";
pub const PREFS: &str = "sync-settings.json";

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Auto,
    Drive,
    Github,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Save,
    Backup,
    Restore,
    Daily,
    Select(Mode),
    Toggle,
    Detect,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub account: String,
    pub folder: PathBuf,
    pub mode: Mode,
    pub repo: String,
    pub branch: String,
    pub daily: bool,
    pub time: String,
    attempted: Option<i64>,
    pub last: String,
    pub status: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            account: String::new(),
            folder: PathBuf::new(),
            mode: Mode::Auto,
            repo: String::new(),
            branch: "main".into(),
            daily: false,
            time: "22:00".into(),
            attempted: None,
            last: "尚未备份".into(),
            status: String::new(),
        }
    }
}
impl Settings {
    fn minute(&self) -> Result<i64, Failure> {
        let err = "时间格式应为 HH:MM，例如 22:00";
        let (h, m) = self.time.split_once(':').ok_or(err)?;
        if h.len() != 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit()) {
            return Err(err);
        }
        let (h, m) = (h.parse::<i64>().map_err(|_| err)?, m.parse::<i64>().map_err(|_| err)?);
        if h > 23 || m > 59 {
            return Err(err);
        }
        Ok(h * 60 + m)
    }
    fn due(&self, now: i64) -> bool {
        self.daily && self.attempted != Some(now.div_euclid(DAY)) && self.minute().is_ok_and(|m| now.rem_euclid(DAY) / 60 >= m)
    }
    fn name(&self) -> Result<String, Failure> {
        let account = self.account.trim().to_lowercase();
        if account.is_empty() {
            return Err("请输入账号名");
        }
        let digest = util::sha256(account.as_bytes());
        Ok(format!("profile-{}.cdsync", digest.get(..16).ok_or("账号摘要生成失败")?))
    }
}

#[derive(Default)]
pub struct Panel {
    pub saved: Settings,
    pub draft: Settings,
    pub busy: bool,
    pub choosing_folder: bool,
}
impl State {
    pub fn sync_fields(&mut self) {
        let s = &self.sync.saved;
        self.sync.draft = s.clone();
        for (field, value) in [(Field::SyncAccount, &s.account), (Field::SyncRepo, &s.repo), (Field::SyncBranch, &s.branch), (Field::SyncTime, &s.time)] {
            self.drafts.insert(field, TextBox::new(value));
        }
        self.forget_sync_input();
    }
    pub fn forget_sync_input(&mut self) {
        self.drafts.remove(&Field::SyncPass);
        self.drafts.remove(&Field::SyncPat);
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Credentials {
    name: String,
    key: Option<Key>,
    token: String,
}
impl Credentials {
    fn read(path: &Path) -> Result<Self, Failure> {
        match fs::read(path) {
            Ok(data) => serde_json::from_slice(&crypto::dpapi(&data, false)?).map_err(|_| "凭据格式无效"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err("无法读取本机凭据"),
        }
    }
    fn save(&self, path: &Path) -> Result<(), Failure> {
        let bytes = serde_json::to_vec(self).map_err(|_| "凭据编码失败")?;
        store::write_atomic(path, &crypto::dpapi(&bytes, true)?).map_err(|_| "本机凭据保存失败")
    }
}

pub struct Outcome {
    action: Command,
    settings: Settings,
    result: Result<(&'static str, Option<Vec<u8>>), Failure>,
}
fn run(s: &Settings, action: Command, pass: &str, pat: &str, cfg: &Config, path: &Path) -> Result<(&'static str, Option<Vec<u8>>), Failure> {
    let name = s.name()?;
    // Saving a disabled schedule must still work after a Windows profile change.
    if action == Command::Save && !s.daily && pass.is_empty() && pat.is_empty() {
        return Ok(("设置已保存", None));
    }
    let mut creds = match Credentials::read(path) {
        Ok(existing) => existing,
        Err(_) if !pass.is_empty() => Credentials::default(),
        Err(e) => return Err(e),
    };
    if !pat.is_empty() {
        creds.token = pat.into()
    }
    let mut remote = if action == Command::Save { None } else { Some(backend::Remote::new(s, &creds.token, &name)?) };
    let old = match &mut remote {
        Some(r) => r.read()?,
        None => None,
    };
    if action == Command::Restore && old.is_none() {
        return Err("云端未找到该账号的备份");
    }
    let cached = creds.key.take().filter(|_| creds.name == name);
    let salt = old.as_deref().map(Key::salt).transpose()?.or_else(|| cached.as_ref().map(|k| k.salt));
    if pass.is_empty() && cached.as_ref().is_some_and(|k| Some(k.salt) != salt) {
        return Err("云端密钥与本机不同，请重新输入口令");
    }
    let key = if pass.is_empty() { cached.ok_or("首次使用该账号，请输入口令")? } else { Key::derive(pass, salt)? };
    // Never replace an existing backup with one encrypted under a mistyped key.
    let plain = old.as_deref().map(|b| key.open(&name, b)).transpose()?;
    let result = if let Some(remote) = remote {
        if action == Command::Restore {
            snapshot::merge(cfg, plain.as_deref().ok_or(INVALID)?)?;
            (remote.label(), plain)
        } else {
            remote.write(&key.seal(&name, &snapshot::export(cfg)?)?)?;
            (remote.label(), None)
        }
    } else {
        ("设置已保存", None)
    };
    if action != Command::Daily {
        creds.name = name;
        creds.key = Some(key);
        creds.save(path)?;
    }
    Ok(result)
}

impl App {
    pub fn sync_action(&mut self, action: Command) {
        let st = &mut self.st;
        if st.sync.busy {
            return;
        }
        self.dirty |= topic::VIEW;
        match action {
            Command::Select(mode) => {
                st.sync.draft.mode = mode;
                return;
            }
            Command::Toggle => {
                st.sync.draft.daily ^= true;
                return;
            }
            Command::Detect => {
                st.sync.draft.folder.clear();
                return;
            }
            _ => (),
        }
        let mut s = st.sync.saved.clone();
        let (pass, pat) = if action == Command::Daily {
            s.attempted = Some(st.now.div_euclid(DAY));
            st.sync.saved.attempted = s.attempted;
            if store::save(&file(PREFS), &s).is_err() {
                self.say("自动备份未执行", "无法保存定时记录");
                return;
            }
            (String::new(), String::new())
        } else {
            s.account = st.draft(Field::SyncAccount).trim().into();
            s.repo = st.draft(Field::SyncRepo).trim().into();
            s.branch = st.draft(Field::SyncBranch).trim().into();
            s.time = st.draft(Field::SyncTime).trim().into();
            s.mode = st.sync.draft.mode;
            s.folder = st.sync.draft.folder.clone();
            s.daily = st.sync.draft.daily;
            if let Err(e) = s.minute().and_then(|_| s.name()) {
                self.say("同步设置", e);
                return;
            }
            if s.name() != st.sync.saved.name() {
                s.last = Settings::default().last;
                s.attempted = None;
            }
            let pass = st.draft(Field::SyncPass).to_owned();
            let pat = st.draft(Field::SyncPat).trim().to_owned();
            st.forget_sync_input();
            (pass, pat)
        };
        let cfg = st.cfg.clone();
        let link = self.link.clone();
        st.sync.busy = true;
        util::thread("profile-sync", move || {
            let result = run(&s, action, &pass, &pat, &cfg, &file(SECRET));
            link.send(Msg::Synced(Box::new(Outcome { action, settings: s, result })));
        });
    }
    pub fn sync_minute(&mut self) {
        if self.st.sync.saved.due(self.st.now) {
            self.sync_action(Command::Daily)
        }
    }
    pub fn synced(&mut self, outcome: Outcome) {
        self.st.sync.busy = false;
        let Outcome { action, mut settings, result } = outcome;
        let now = util::local_now();
        let stamp = format!("{} {:02}:{:02}", Date::of(now).key(), now.rem_euclid(DAY) / 3600, now.rem_euclid(3600) / 60);
        let result = result.and_then(|(label, plain)| {
            if let Some(bytes) = plain {
                let cfg = snapshot::merge(&self.st.cfg, &bytes)?;
                let backup = self.replace_profile(cfg).map_err(|_| "本地备份或写入失败，未应用还原")?;
                Ok(format!("已从{label}还原，原配置备份在 {}", backup.display()))
            } else if action == Command::Save {
                Ok(label.into())
            } else {
                settings.last = format!("{stamp} · {label}");
                if settings.minute().is_ok_and(|m| now.rem_euclid(DAY) / 60 >= m) {
                    settings.attempted = Some(now.div_euclid(DAY))
                }
                Ok(format!("已备份到{label}"))
            }
        });
        if result.is_err() {
            settings = self.st.sync.saved.clone()
        }
        settings.status = match result {
            Ok(msg) => msg,
            Err(e) => format!("{stamp} · {e}"),
        };
        if store::save(&file(PREFS), &settings).is_err() {
            settings.status.push_str("。本机同步设置写入失败")
        }
        self.say("配置同步", &settings.status);
        self.st.sync.saved = settings;
        self.dirty |= topic::VIEW;
    }
}
