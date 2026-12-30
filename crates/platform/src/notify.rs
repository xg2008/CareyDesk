//! Notifications that other apps show.
mod t3;
use crate::sqlite::Db;
use crate::Post;
use smooth_core::toast::{face, lines, link, Face};
use std::collections::HashSet;
use std::ffi::CStr;
use std::path::Path;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u64,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u64>, bool),
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Look,
    Remove(u64),
    Clear,
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let dir = std::env::var_os("LOCALAPPDATA")?;
    let db = Db::open(&Path::new(&dir).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: u64::from(*id),
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: u64::from(n.Id()?),
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        link: None,
    })
}

fn update_prompt(sender: &str, title: &str, body: &str) -> bool {
    let source = sender.to_lowercase().replace(' ', "");
    let text = format!("{title} {body}").to_lowercase().replace(' ', "");
    if ["windowsupdate", "windows更新"].iter().any(|s| source.contains(s)) {
        return true;
    }
    // Do not hide chat or email merely because a message discusses updates.
    if !source.is_empty() && !source.contains("windows") && !source.contains("systemtoast") && !source.contains("musnotification") {
        return false;
    }

    ["更新并关机", "更新并重启", "需要重启以完成更新", "需要重新启动以完成更新", "restarttofinishupdating", "windowsupdate", "windows更新"].iter().any(|s| text.contains(s))
}
#[test]
fn windows_update_reminders() {
    for s in ["Windows 更新", "Windows Update", "更新并关机", "需要重启以完成更新"] {
        assert!(update_prompt("Windows", "", s))
    }
    assert!(!update_prompt("T3 Code", "任务完成", "更新了文件"));
    assert!(!update_prompt("微信", "联系人", "讨论 Windows Update"));
}

fn identifies_t3(s: &str) -> bool {
    let value = s.to_ascii_lowercase().replace([' ', '-', '_', '.'], "");
    value.contains("t3code") || value == "t3"
}

pub fn t3_window(w: &crate::wins::Win) -> bool {
    let exe = crate::util::file_stem(&w.exe);
    identifies_t3(&w.aumid) || identifies_t3(&exe) || (exe.eq_ignore_ascii_case("electron") && identifies_t3(&w.title))
}

impl Note {
    pub fn is_t3(&self) -> bool {
        self.app == t3::APP
    }
    fn normalize(&mut self) -> bool {
        if self.title.trim().is_empty() && self.body.trim().is_empty() {
            return false;
        }
        let sender = format!("{} {}", self.aumid, self.app);
        let generic = sender.trim().is_empty() || ["electron", "chrome", "firefox", "edge", "browser", "brave", "opera"].iter().any(|s| sender.to_ascii_lowercase().contains(s));
        if identifies_t3(&self.aumid)
            || identifies_t3(&self.app)
            || self.link.as_ref().is_some_and(|l| l.starts_with("t3code://"))
            || generic && (identifies_t3(&self.title) || identifies_t3(&self.body))
        {
            self.app = t3::APP.into();
            self.aumid = t3::ID.into();
            true
        } else {
            !update_prompt(&sender, &self.title, &self.body)
        }
    }
}

#[derive(Default)]
struct Toasts {
    notes: Vec<Note>,
    looked: Option<Vec<u32>>,
    late: u32,
}
impl Toasts {
    fn refresh(&mut self, l: &UserNotificationListener) {
        let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else { return };
        let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
        if self.looked.as_ref() == Some(&ids) {
            return;
        }
        let mut now = match read(&ids, &self.notes) {
            Some(v) => v,
            None if self.late < 5 => {
                self.late += 1;
                return;
            }
            None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
        };
        self.late = if now.len() < ids.len() && self.late < 5 { self.late + 1 } else { 0 };
        self.looked = (self.late == 0).then_some(ids);
        now.retain_mut(Note::normalize);
        self.notes = now;
    }
}

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        let listener = UserNotificationListener::Current().ok();
        let allowed = |l: &UserNotificationListener| l.GetAccessStatus().is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if let Some(l) = listener.as_ref().filter(|l| !allowed(l)) {
            let _ = l.RequestAccessAsync();
        }
        let mut inbox = t3::Inbox::new(crate::util::data_dir().join("dismissed-t3-notes.json"));
        let mut windows = Toasts::default();
        let mut last: Vec<Note> = vec![];
        let mut previous_access = None;
        loop {
            let listener = listener.as_ref().filter(|l| allowed(l));
            let access = listener.is_some();
            if let Some(l) = listener {
                windows.refresh(l);
            } else {
                windows = Toasts::default();
            }
            inbox.poll();
            let now = inbox.merge(&windows.notes, crate::util::now());
            if now != last || previous_access != Some(access) {
                let seen: HashSet<_> = last.iter().map(|n| n.id).collect();
                // The agents worker already handles desktop alerts for projected runs.
                let new = now.iter().filter(|n| previous_access == Some(true) && n.id <= u32::MAX as u64 && !seen.contains(&n.id)).map(|n| n.id).collect();
                last = now.clone();
                previous_access = Some(access);
                post(Event::All(now, new, access));
            }
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(Cmd::Remove(id)) => {
                    if let Some(n) = last.iter().find(|n| n.id == id) {
                        inbox.dismiss(n, &windows.notes);
                    }
                    if let (Some(l), Ok(id)) = (listener, u32::try_from(id)) {
                        let _ = l.RemoveNotification(id);
                    }
                }
                Ok(Cmd::Clear) => {
                    inbox.clear(&windows.notes);
                    if let Some(l) = listener {
                        let _ = l.ClearNotifications();
                    }
                }
                Ok(Cmd::Look) | Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
    });
    tx
}
