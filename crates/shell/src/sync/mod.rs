//! Per-machine sync settings and credentials are deliberately outside Config.
mod backend;
pub(crate) use backend::google_drive_root;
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
use crypto::Passphrase;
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
    ConfirmPass,
    Save,
    Backup,
    Restore,
    Daily,
    Select(Mode),
    Toggle,
    Reveal,
    Detect,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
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
}

#[derive(Default)]
pub struct Panel {
    pub saved: Settings,
    pub draft: Settings,
    pub busy: bool,
    pub reveal: bool,
    pub choosing_folder: bool,
    pub pass_dirty: bool,
    pub pass_feedback: String,
}
impl State {
    pub fn sync_fields(&mut self) {
        let s = &self.sync.saved;
        self.sync.draft = s.clone();
        for (field, value) in [(Field::SyncRepo, &s.repo), (Field::SyncBranch, &s.branch), (Field::SyncTime, &s.time)] {
            self.drafts.insert(field, TextBox::new(value));
        }
        self.sync.pass_feedback.clear();
        self.forget_sync_input();
    }
    pub fn forget_sync_input(&mut self) {
        self.sync.reveal = false;
        self.sync.pass_dirty = false;
        self.drafts.remove(&Field::SyncPass);
        self.drafts.remove(&Field::SyncPat);
    }
}

pub(crate) fn prepare_confirm(st: &mut State) -> Result<String, Failure> {
    let pass = st.draft(Field::SyncPass).to_owned();
    if let Err(e) = Passphrase::new(&pass) {
        st.sync.pass_feedback = if e == "请输入同步口令" { e.into() } else { "口令格式无效".into() };
        st.sync.saved.status = e.into();
        return Err(e);
    }
    st.forget_sync_input();
    Ok(pass)
}

#[derive(Serialize, Deserialize, Default)]
struct Credentials {
    // v1 stored a derived key only. Keep its PAT and ask for a new passphrase.
    #[serde(default)]
    passphrase: String,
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
fn run(s: &mut Settings, action: Command, pass: &str, pat: &str, cfg: &Config, path: &Path) -> Result<(&'static str, Option<Vec<u8>>), Failure> {
    if action == Command::ConfirmPass {
        let checked = Passphrase::new(pass)?;
        checked.name()?;
        let mut creds = Credentials::read(path).unwrap_or_default();
        let changed = !creds.passphrase.trim().eq_ignore_ascii_case(pass.trim());
        if changed {
            s.last = Settings::default().last;
            s.attempted = None;
        }
        creds.passphrase = pass.to_owned();
        creds.save(path)?;
        return Ok((if changed { "同步口令已确认并保存" } else { "同步口令已确认" }, None));
    }
    // Saving a disabled schedule must still work after a Windows profile change.
    if action == Command::Save && !s.daily && pass.is_empty() && pat.is_empty() {
        return Ok(("设置已保存", None));
    }
    let mut creds = match Credentials::read(path) {
        Ok(existing) => existing,
        Err(_) if !pass.is_empty() => Credentials::default(),
        Err(e) => return Err(e),
    };
    if !pass.is_empty() {
        if !creds.passphrase.trim().eq_ignore_ascii_case(pass.trim()) {
            s.last = Settings::default().last;
            s.attempted = None;
        }
        creds.passphrase = pass.to_owned();
    }
    let pass = Passphrase::new(&creds.passphrase)?;
    let name = pass.name()?;
    if !pat.is_empty() {
        creds.token = pat.into()
    }
    let result = if action == Command::Save {
        ("设置已保存", None)
    } else {
        let mut remote = backend::Remote::new(s, &creds.token, &name)?;
        // Authenticate an existing file before replacing it, even on a scheduled backup.
        let plain = remote.read()?.map(|b| pass.open(&name, &b)).transpose()?;
        if action == Command::Restore {
            let bytes = plain.ok_or("未找到与此口令匹配的备份")?;
            snapshot::merge(cfg, &bytes)?;
            (remote.label(), Some(bytes))
        } else {
            let bytes = match plain {
                Some(previous) => snapshot::export_with_remote(cfg, Some(&previous))?,
                None => snapshot::export(cfg)?,
            };
            remote.write(&pass.seal(&name, &bytes)?)?;
            (remote.label(), None)
        }
    };
    if action != Command::Daily {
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
            Command::Reveal => {
                if !st.sync.reveal && st.draft(Field::SyncPass).is_empty() {
                    match Credentials::read(&file(SECRET)) {
                        Ok(c) => {
                            st.drafts.insert(Field::SyncPass, TextBox::new(&c.passphrase));
                        }
                        Err(e) => {
                            self.say("同步口令", e);
                            return;
                        }
                    }
                }
                st.sync.reveal ^= true;
                return;
            }
            Command::Detect => {
                st.sync.draft.folder.clear();
                return;
            }
            Command::ConfirmPass => {
                let pass = match prepare_confirm(st) {
                    Ok(pass) => pass,
                    Err(e) => {
                        self.say("同步口令", e);
                        return;
                    }
                };
                if self.st.field == Some(Field::SyncPass) {
                    self.set_field(None);
                }
                let mut s = self.st.sync.saved.clone();
                let cfg = self.st.cfg.clone();
                let link = self.link.clone();
                self.st.sync.busy = true;
                util::thread("profile-sync", move || {
                    let result = run(&mut s, Command::ConfirmPass, &pass, "", &cfg, &file(SECRET));
                    link.send(Msg::Synced(Box::new(Outcome { action: Command::ConfirmPass, settings: s, result })));
                });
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
            s.repo = st.draft(Field::SyncRepo).trim().into();
            s.branch = st.draft(Field::SyncBranch).trim().into();
            s.time = st.draft(Field::SyncTime).trim().into();
            s.mode = st.sync.draft.mode;
            s.folder = st.sync.draft.folder.clone();
            s.daily = st.sync.draft.daily;
            if let Err(e) = s.minute() {
                self.say("同步设置", e);
                return;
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
            let result = run(&mut s, action, &pass, &pat, &cfg, &file(SECRET));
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
            } else if matches!(action, Command::Save | Command::ConfirmPass) {
                Ok(label.into())
            } else {
                settings.last = format!("{stamp} · {label}");
                if settings.minute().is_ok_and(|m| now.rem_euclid(DAY) / 60 >= m) {
                    settings.attempted = Some(now.div_euclid(DAY))
                }
                Ok(format!("已备份到{label}"))
            }
        });
        if action == Command::ConfirmPass {
            self.st.sync.pass_dirty = false;
            self.st.sync.pass_feedback = match &result {
                Ok(_) => "同步口令已确认".into(),
                Err(e) => (*e).into(),
            };
        } else if action == Command::Save && result.is_ok() {
            self.st.sync.pass_dirty = false;
            self.st.sync.pass_feedback.clear();
        }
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
        self.say(if action == Command::ConfirmPass { "同步口令" } else { "配置同步" }, &settings.status);
        self.st.sync.saved = settings;
        self.dirty |= topic::VIEW;
    }
}
