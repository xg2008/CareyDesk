//! A title often counts the same messages as the notification centre. Take
//! the higher count, and use a flash only when neither source has a number.
use crate::state::State;
use smooth_platform::notify::Note;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Read {
    notes: HashSet<(u32, i64)>,
    titles: HashMap<isize, (u32, u32)>,
}
pub fn toggle(muted: &mut Vec<String>, id: &str) {
    if muted.iter().any(|k| k == id) {
        muted.retain(|k| k != id)
    } else {
        muted.push(id.into())
    }
}
fn family(s: &str) -> Option<u8> {
    let key = s.to_lowercase().replace([' ', '-', '_', '.'], "");
    if ["企业微信", "wecom", "wxwork", "wework", "wechatwork"].iter().any(|s| key.contains(s)) {
        Some(1)
    } else if ["微信", "wechat", "weixin"].iter().any(|s| key.contains(s)) {
        Some(2)
    } else if key.contains("t3code") {
        Some(3)
    } else {
        None
    }
}
fn count(s: &str) -> u32 {
    for (i, ch) in s.char_indices() {
        let end = match ch {
            '(' => ')',
            '[' => ']',
            '（' => '）',
            '【' => '】',
            _ => continue,
        };
        if let Some((value, _)) = s[i + ch.len_utf8()..].split_once(end) {
            if let Ok(n) = value.trim().trim_end_matches('+').parse::<u32>() {
                if n > 0 {
                    return n;
                }
            }
        }
    }
    0
}
fn aggregate(notes: u32, title: u32, flash: bool) -> Option<String> {
    match notes.max(title) {
        0 => flash.then(String::new),
        1..=99 => Some(notes.max(title).to_string()),
        _ => Some("99+".into()),
    }
}
impl State {
    fn belongs(&self, id: &str, n: &Note) -> bool {
        if !n.aumid.is_empty() && (id.eq_ignore_ascii_case(&n.aumid) || self.wins.iter().any(|w| w.aumid.eq_ignore_ascii_case(&n.aumid) && self.owner.get(&w.hwnd).is_some_and(|x| x == id))) {
            return true;
        }
        let name = self.app_name(id);
        if let Some(f) = family(&name).or_else(|| family(id)) {
            return family(&n.app).or_else(|| family(&n.aumid)) == Some(f);
        }
        self.sender(n) == id || (!name.is_empty() && n.app.eq_ignore_ascii_case(&name))
    }
    pub fn read_app(&mut self, id: &str) {
        let keys: Vec<_> = self.notes.iter().filter(|n| self.belongs(id, n)).map(|n| (n.id, n.at)).collect();
        self.badges.notes.extend(keys);
        for w in self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|k| k == id)) {
            self.attention.remove(&w.hwnd);
            self.badges.titles.insert(w.hwnd, (w.pid, count(&w.title)));
        }
    }
    pub fn sync_read(&mut self) {
        self.badges.notes.retain(|key| self.notes.iter().any(|n| (n.id, n.at) == *key));
        self.badges.titles.retain(|h, seen| self.wins.iter().any(|w| w.hwnd == *h && (w.pid, count(&w.title)) == *seen));
        if let Some(id) = self.owner.get(&self.active).cloned() {
            self.read_app(&id)
        }
    }
    pub fn badge(&self, id: &str) -> Option<String> {
        if self.cfg.bar.muted_badge_apps.iter().any(|k| k == id) || self.owner.get(&self.active).is_some_and(|k| k == id) {
            return None;
        }
        let notes = self.notes.iter().filter(|n| !self.badges.notes.contains(&(n.id, n.at)) && self.belongs(id, n)).count() as u32;
        let (mut title, mut flash) = (0, false);
        for w in self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|k| k == id)) {
            flash |= self.attention.contains(&w.hwnd);
            if !self.badges.titles.contains_key(&w.hwnd) {
                title = title.max(count(&w.title));
            }
        }
        aggregate(notes, title, flash)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources() {
        assert_eq!(count("T3 Code (3)"), 3);
        assert_eq!(count("[5] 微信"), 5);
        assert_eq!(count("a (x)"), 0);
        assert_eq!(aggregate(2, 5, true).as_deref(), Some("5"));
        assert_eq!(aggregate(101, 0, false).as_deref(), Some("99+"));
        assert_eq!(aggregate(0, 0, true).as_deref(), Some(""));
        assert_eq!(aggregate(0, 0, false), None);
        assert_ne!(family("企业微信"), family("Weixin.exe"));
        assert_eq!(family("T3 Code"), family("t3-code.exe"));
    }
    #[test]
    fn mute_is_per_app() {
        let mut cfg = smooth_core::config::Config::default();
        for id in ["Weixin", "T3 Code", "Weixin"] {
            toggle(&mut cfg.bar.muted_badge_apps, id);
        }
        let saved = serde_json::to_string(&cfg).unwrap();
        assert_eq!(smooth_core::config::Config::parse(&saved).bar.muted_badge_apps, ["T3 Code"]);
    }
}

#[test]
fn foreground_click_and_notification_removal() {
    let mut st = crate::render::demo(true, None, None);
    let id = st.owner[&1].clone();
    let mut note = st.notes[0].clone();
    note.aumid = id.clone();
    note.id = 100;
    st.notes = vec![note.clone()];
    note.id = 101;
    st.notes.push(note.clone());
    assert_eq!(st.badge(&id).as_deref(), Some("2"));
    st.notes.pop();
    assert_eq!(st.badge(&id).as_deref(), Some("1"));
    st.attention.insert(1);
    st.wins[0].title = "[5] Inbox".into();
    st.active = 1;
    st.sync_read();
    st.active = 0;
    assert_eq!(st.badge(&id), None);
    st.notes.push(note);
    st.sync_read();
    assert_eq!(st.badge(&id).as_deref(), Some("1"));
    st.read_app(&id);
    assert_eq!(st.badge(&id), None);
    st.wins[0].title = "[6] Inbox".into();
    st.sync_read();
    assert_eq!(st.badge(&id).as_deref(), Some("6"));
}
