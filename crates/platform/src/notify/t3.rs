//! Local T3 inbox. The worker owns both the SQLite snapshots and the dismissal journal.
use super::Note;
use crate::{agents, sqlite::Db, util};
use smooth_core::store;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

pub(super) const APP: &str = "T3 Code";
pub(super) const ID: &str = "com.t3tools.t3code";
const WEEK: i64 = 7 * 86400;
const LIMIT: usize = 50;

// The high bit is never used by a Windows UserNotification (DWORD).
fn key(source: &str, id: &str) -> u64 {
    source.bytes().chain([0]).chain(id.bytes()).fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)) | (1 << 63)
}

fn journal_key(n: &Note) -> u64 {
    if n.id > u32::MAX as u64 {
        n.id
    } else {
        key("toast", &format!("{}:{}", n.id, n.at))
    }
}

#[derive(Clone)]
struct Entry {
    thread: String,
    name: String,
    note: Note,
}

fn summary(text: &str) -> String {
    text.lines().map(str::trim).find(|s| !s.is_empty()).unwrap_or("").trim_start_matches(['#', ' ', '*', '>']).replace(['*', '\u{60}'], "").chars().take(120).collect()
}

fn read(path: &Path, now: i64) -> Option<Vec<Entry>> {
    let db = Db::open(path)?;
    let since = now - WEEK;
    let mut out = vec![];
    // V2 and legacy projections can coexist. A request ID takes precedence over
    // the corresponding aggregate counter, even when there are several prompts.
    let mut add = |source: &str, fields: Vec<String>| {
        let Ok([id, thread, name, status, at, body]) = <[String; 6]>::try_from(fields) else { return };
        let Ok(at) = at.parse::<i64>() else { return };
        let name = name.trim().to_owned();
        if name.is_empty() || at < since || at > now {
            return;
        }
        let (label, fallback) = match status.as_str() {
            "completed" => ("任务已完成", "点击查看执行结果"),
            "failed" => ("执行失败", "点击查看失败详情"),
            "interrupted" => ("任务中断", "点击查看中断详情"),
            "input" => ("等待输入", "需要你的回复"),
            "approval" => ("等待审批", "需要你的授权"),
            "plan" => ("待确认方案", "请查看并确认方案"),
            "scheduled" => ("定时任务已完成", "点击查看定时任务"),
            "schedule_failed" => ("定时任务失败", "点击查看定时任务"),
            "done" => ("工作流已完成", "点击查看工作流"),
            "error" => ("工作流失败", "点击查看工作流"),
            "paused" => ("工作流等待中", "点击查看工作流"),
            _ => return,
        };
        let title = format!("{label} · {name}");
        if source == "counter" && out.iter().any(|e: &Entry| e.thread == thread && e.note.title == title) {
            return;
        }
        let body = summary(&body);
        let note = Note { id: key(source, &id), app: APP.into(), aumid: ID.into(), title, body: if body.is_empty() { fallback.into() } else { body }, at, face: None, link: None };
        out.push(Entry { thread, name, note });
    };
    // Keep the large message payloads out of the sort. The correlated lookup uses
    // the run_id index, so different runs in one thread never share an answer.
    let runs = db.rows(
        c"
        WITH recent AS (
          SELECT r.run_id,r.thread_id,t.title,r.status,coalesce(r.completed_at,r.requested_at) AS stamp
          FROM orchestration_v2_projection_runs r JOIN orchestration_v2_projection_threads t USING(thread_id)
          WHERE r.status IN ('completed','failed','interrupted') AND t.deleted_at IS NULL AND t.archived_at IS NULL
            AND trim(t.title)<>'' AND coalesce(r.completed_at,r.requested_at)>=strftime('%Y-%m-%dT%H:%M:%S',?1,'unixepoch')
          ORDER BY stamp DESC,r.run_id LIMIT 50)
        SELECT run_id,thread_id,title,status,strftime('%s',stamp),
          (SELECT substr(json_extract(m.payload_json,'$.text'),1,512)
           FROM orchestration_v2_projection_messages m
           WHERE m.run_id=recent.run_id AND m.role='assistant' AND m.streaming=0 AND json_valid(m.payload_json)
             AND trim(json_extract(m.payload_json,'$.text'))<>''
           ORDER BY m.created_at DESC,m.message_id DESC LIMIT 1)
        FROM recent",
        since,
    )?;
    for row in runs {
        add("run", row);
    }
    for row in db
        .rows(
            c"
        SELECT r.runtime_request_id,r.thread_id,t.title,
          CASE WHEN r.kind LIKE '%plan%' THEN 'plan' WHEN r.kind LIKE '%input%' OR r.kind LIKE '%question%' THEN 'input' ELSE 'approval' END,
          strftime('%s',r.created_at),CASE WHEN json_valid(r.payload_json) THEN
            coalesce(json_extract(r.payload_json,'$.questions[0].question'),json_extract(r.payload_json,'$.message')) END
        FROM orchestration_v2_projection_runtime_requests r JOIN orchestration_v2_projection_threads t USING(thread_id)
        WHERE r.resolved_at IS NULL AND r.status NOT IN ('resolved','cancelled','rejected','expired','closed')
          AND t.deleted_at IS NULL AND t.archived_at IS NULL ORDER BY r.created_at DESC LIMIT 50",
            since,
        )
        .unwrap_or_default()
    {
        add("request", row);
    }
    for row in db
        .rows(
            c"
        WITH kinds(kind) AS (VALUES('approval'),('input'),('plan'))
        SELECT thread_id||':'||kind||':'||coalesce(latest_turn_id,updated_at),thread_id,title,kind,strftime('%s',updated_at),''
        FROM projection_threads CROSS JOIN kinds
        WHERE deleted_at IS NULL AND archived_at IS NULL AND
          CASE kind WHEN 'approval' THEN pending_approval_count>0 WHEN 'input' THEN pending_user_input_count>0 ELSE has_actionable_proposed_plan=1 END
        ORDER BY updated_at DESC LIMIT 50",
            since,
        )
        .unwrap_or_default()
    {
        add("counter", row);
    }
    for row in db
        .rows(
            c"
        SELECT run_id,'',coalesce(nullif(title,''),workflow),
          CASE WHEN status IN ('failed','interrupted','cancelled','error') THEN 'error'
               WHEN ended_at IS NULL THEN 'paused' ELSE 'done' END,
          strftime('%s',coalesce(ended_at,updated_at)),substr(detail,1,512)
        FROM workflow_runs WHERE ended_at IS NOT NULL OR status IN ('paused','waiting','suspended','blocked','held') OR held=1
        ORDER BY coalesce(ended_at,updated_at) DESC LIMIT 50",
            since,
        )
        .unwrap_or_default()
    {
        add("workflow", row);
    }
    for row in db
        .rows(
            c"
        SELECT s.task_id||':'||s.last_run_at,s.thread_id,s.title,
          CASE WHEN s.last_run_status IN ('succeeded','completed','success') THEN 'scheduled' ELSE 'schedule_failed' END,
          strftime('%s',s.last_run_at),substr(s.last_run_error,1,512)
        FROM scheduled_tasks s LEFT JOIN orchestration_v2_projection_threads t ON s.thread_id=t.thread_id
        WHERE s.last_run_status IN ('succeeded','completed','success','failed','interrupted') AND t.archived_at IS NULL AND t.deleted_at IS NULL
        ORDER BY s.last_run_at DESC LIMIT 50",
            since,
        )
        .unwrap_or_default()
    {
        add("schedule", row);
    }
    out.sort_by_key(|e| std::cmp::Reverse((e.note.at, e.note.id)));
    out.truncate(LIMIT);
    Some(out)
}

pub(super) struct Inbox {
    entries: Vec<Entry>,
    file: PathBuf,
    dismissed: BTreeMap<u64, i64>,
    stamp: Option<(u64, SystemTime)>,
    checked: Option<Instant>,
    dirty: bool,
    // A toast may arrive before its run is committed. Keep it only until matched.
    pending: Vec<Note>,
}

impl Inbox {
    pub fn new(file: PathBuf) -> Self {
        Self { entries: vec![], dismissed: store::load(&file), file, stamp: None, checked: None, dirty: false, pending: vec![] }
    }
    fn flush(&mut self, now: i64) {
        if self.dirty {
            self.dismissed.retain(|_, at| *at >= now - WEEK);
            self.dirty = store::save(&self.file, &self.dismissed).is_err();
        }
    }
    pub fn poll(&mut self) {
        let now = util::now();
        self.flush(now);
        let Some(root) = agents::root() else { return };
        let stamp = agents::stamp(&root);
        if self.stamp == stamp && self.checked.is_some_and(|t| t.elapsed().as_secs() < 30) {
            return;
        }
        let path = root.join(r"userdata\statev2.sqlite");
        if !path.is_file() {
            self.entries.clear();
            self.stamp = None;
            return;
        }
        if let Some(entries) = read(&path, now) {
            self.entries = entries;
            self.resolve_pending(now);
            self.stamp = stamp;
            self.checked = Some(Instant::now());
        }
    }
    fn resolve_pending(&mut self, now: i64) {
        for toast in std::mem::take(&mut self.pending) {
            if let Some(entry) = self.matching(&toast).filter(|e| e.note.at <= toast.at + 2) {
                self.dismissed.insert(entry.note.id, entry.note.at);
                self.dirty = true;
            } else if now <= toast.at + 120 {
                self.pending.push(toast);
            }
        }
        self.flush(now);
    }
    fn matching(&self, n: &Note) -> Option<&Entry> {
        let text = format!("{}\n{}", n.title, n.body);
        self.entries
            .iter()
            .filter(|e| {
                e.note.at.abs_diff(n.at) <= 120
                    && ((!e.thread.is_empty() && n.link.as_ref().is_some_and(|l| l.contains(&e.thread) || l.contains(&smooth_core::search::encode(&e.thread))))
                        || text.lines().any(|line| line.trim() == e.name || (e.name.chars().count() >= 3 && line.contains(&e.name))))
            })
            .min_by_key(|e| e.note.at.abs_diff(n.at))
    }
    pub fn dismiss(&mut self, n: &Note, windows: &[Note]) {
        if !n.is_t3() {
            return;
        }
        self.dismissed.insert(journal_key(n), n.at);
        if n.id <= u32::MAX as u64 {
            self.pending.push(n.clone());
        }
        for w in windows.iter().filter(|w| w.is_t3()) {
            if self.matching(w).is_some_and(|e| e.note.id == n.id) {
                self.dismissed.insert(journal_key(w), w.at);
            }
        }
        self.dirty = true;
    }
    pub fn clear(&mut self, windows: &[Note]) {
        // Include projected records displaced by system toasts, otherwise clearing
        // Windows would immediately bring older records back above the limit.
        for e in &self.entries {
            self.dismissed.insert(e.note.id, e.note.at);
        }
        for w in windows.iter().filter(|w| w.is_t3()) {
            self.dismissed.insert(journal_key(w), w.at);
            if self.matching(w).is_none() {
                self.pending.push(w.clone());
            }
        }
        self.dirty = true;
    }
    pub fn merge(&self, windows: &[Note], now: i64) -> Vec<Note> {
        let mut out: Vec<_> = self.entries.iter().map(|e| e.note.clone()).collect();
        for w in windows {
            if w.is_t3() && self.matching(w).is_some() {
                continue;
            }
            out.push(w.clone());
        }
        out.sort_by_key(|n| std::cmp::Reverse(n.at));
        let mut count = 0;
        out.retain(|n| {
            if !n.is_t3() {
                return true;
            }
            if n.at < now - WEEK {
                return false;
            }
            count += 1;
            count <= LIMIT && !self.dismissed.contains_key(&journal_key(n))
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::fs;
    const NOW: i64 = 1704067200;
    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("carey-notes-{}-{name}-{}", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()))
    }
    #[test]
    fn projections_are_read_only_and_respect_lifecycle() {
        let path = temp("fixture");
        assert!(read(&path, NOW).is_none() && !path.exists());
        let db = Db::fixture(&path).unwrap();
        for sql in r#"
        CREATE TABLE orchestration_v2_projection_threads(thread_id,title,archived_at,deleted_at);
        CREATE TABLE orchestration_v2_projection_runs(run_id,thread_id,status,requested_at,completed_at);
        CREATE TABLE orchestration_v2_projection_messages(run_id,message_id,created_at,role,streaming,payload_json);
        CREATE TABLE orchestration_v2_projection_runtime_requests(runtime_request_id,thread_id,kind,status,created_at,resolved_at,payload_json);
        CREATE TABLE projection_threads(thread_id,title,latest_turn_id,updated_at,pending_approval_count,pending_user_input_count,has_actionable_proposed_plan,archived_at,deleted_at);
        CREATE TABLE workflow_runs(run_id,title,workflow,status,ended_at,updated_at,held,detail);
        CREATE TABLE scheduled_tasks(task_id,thread_id,title,last_run_at,last_run_status,last_run_error);
        INSERT INTO orchestration_v2_projection_threads VALUES ('live','Example',NULL,NULL),('gone','Gone',NULL,'x'),('old','Old','x',NULL);
        INSERT INTO orchestration_v2_projection_runs VALUES
          ('a','live','completed',NULL,'2023-12-31T23:59:59.000Z'),('b','live','failed',NULL,'2023-12-31T23:57:59Z'),
          ('c','live','interrupted',NULL,'2023-12-31T23:57:55Z'),('d','live','completed',NULL,'2023-12-01T23:57:55Z'),
          ('e','gone','completed',NULL,'2023-12-31T23:59:00Z'),('f','old','completed',NULL,'2023-12-31T23:59:00Z');
        INSERT INTO orchestration_v2_projection_messages VALUES ('a',1,1,'assistant',0,'{"text":"first"}'),('a',2,2,'assistant',0,'{"text":"**answer**\nnext"}'),('a',3,3,'assistant',1,'{"text":"partial"}'),('a',4,4,'system',0,'{}');
        INSERT INTO orchestration_v2_projection_runtime_requests VALUES
          ('x','live','approval','pending','2023-12-31T23:58:00Z',NULL,'{}'),('y','live','user_input','pending','2023-12-31T23:59:00Z',NULL,'{"message":"reply"}'),
          ('z','live','approval','resolved','2023-12-31T23:59:00Z','done','{}');
        INSERT INTO projection_threads VALUES ('live','Example','one','2023-12-31T23:59:00Z',1,1,1,NULL,NULL),
          ('second','Other','two','2023-12-31T23:58:00Z',1,1,0,NULL,NULL);
        INSERT INTO workflow_runs VALUES ('w','Flow','','paused',NULL,'2023-12-31T23:57:00Z',0,'waiting'),('f','Flow','','success','2023-12-31T23:55:00Z',NULL,0,'ok');
        INSERT INTO scheduled_tasks VALUES ('s','live','Daily','2023-12-31T23:56:00Z','succeeded',NULL)
        "#.split(';') {
            db.rows(&CString::new(sql).unwrap(),0).unwrap();
        }
        drop(db);
        let before = fs::read(&path).unwrap();
        let rows = read(&path, NOW).unwrap();
        assert_eq!(rows.len(), 11);
        assert_eq!(rows[0].note.body, "answer");
        assert_eq!(rows[0].note.at, NOW - 1);
        assert!(rows.iter().all(|e| e.note.id > u32::MAX as u64));
        for label in ["任务已完成", "等待审批", "等待输入", "待确认方案", "任务中断", "执行失败", "工作流等待中", "工作流已完成", "定时任务已完成"] {
            assert!(rows.iter().any(|e| e.note.title.starts_with(label)), "{label}");
        }
        assert_eq!(rows[0].note.id, read(&path, NOW).unwrap()[0].note.id);
        assert!(Db::open(&path).unwrap().rows(c"CREATE TABLE forbidden(x)", 0).is_none());
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_file(path).unwrap();
    }

    fn toast(id: u64, at: i64) -> Note {
        Note { id, at, app: APP.into(), aumid: ID.into(), title: "Example".into(), body: "Windows Update".into(), face: None, link: None }
    }
    #[test]
    fn recognizes_t3_before_filtering_updates() {
        for (sender, title) in [(ID, "Update"), ("Electron", "T3 Code"), ("Chrome", "T3-Code"), ("", "T3Code")] {
            let mut n = toast(4, NOW);
            n.app = sender.into();
            n.aumid.clear();
            n.title = title.into();
            assert!(n.normalize() && n.is_t3());
        }
        let mut other = toast(5, NOW);
        other.app = "Chrome".into();
        other.aumid.clear();
        assert!(other.normalize() && !other.is_t3());
    }
    #[test]
    fn merges_per_thread_then_persists_single_and_clear() {
        let path = temp("journal");
        let mut inbox = Inbox::new(path.clone());
        inbox.entries.push(Entry { thread: "thread-id".into(), name: "Example".into(), note: toast(key("run", "a"), NOW - 120) });
        let mut other = toast(8, NOW);
        other.title = "Other".into();
        let mut mail = other.clone();
        mail.id = 9;
        mail.app = "Mail".into();
        mail.at -= 60;
        let mut linked = other.clone();
        linked.id = 10;
        linked.link = Some("t3code://threads/local/thread-id".into());
        let windows = [toast(3, NOW), other, mail, linked];
        let merged = inbox.merge(&windows, NOW);
        assert_eq!(merged.iter().map(|n| n.id).collect::<Vec<_>>(), [8, 9, key("run", "a")]);
        assert_eq!(inbox.merge(&[toast(7, NOW + 1)], NOW + 1).len(), 2);
        inbox.dismiss(&merged[2], &windows);
        inbox.flush(NOW);
        let mut restarted = Inbox::new(path.clone());
        restarted.entries = inbox.entries;
        assert_eq!(restarted.merge(&windows, NOW).len(), 2);
        for n in restarted.merge(&windows, NOW) {
            restarted.dismiss(&n, &windows);
        }
        restarted.flush(NOW);
        assert_eq!(Inbox::new(path.clone()).merge(&windows, NOW), [windows[2].clone()]);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn dismissed_toast_precedes_database_commit() {
        let path = temp("late");
        let mut inbox = Inbox::new(path.clone());
        inbox.dismiss(&toast(12, NOW), &[]);
        inbox.entries.push(Entry { thread: "thread-id".into(), name: "Example".into(), note: toast(key("run", "delayed"), NOW) });
        inbox.resolve_pending(NOW + 3);
        assert!(inbox.merge(&[], NOW + 3).is_empty());
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn bounded_history_does_not_backfill_after_clear() {
        let mut inbox = Inbox::new(temp("limit"));
        let windows: Vec<_> = (1..65).map(|id| toast(id, NOW - id as i64)).collect();
        let notes = inbox.merge(&windows, NOW);
        assert_eq!(notes.len(), 50);
        inbox.entries.push(Entry { thread: "old".into(), name: "Previous".into(), note: toast(key("run", "old"), NOW - 500) });
        inbox.clear(&windows);
        assert!(inbox.merge(&[], NOW).is_empty());
        assert!(inbox.merge(&windows, NOW).is_empty());
        assert!(inbox.merge(&[toast(100, NOW - WEEK - 1)], NOW).is_empty());
    }
}
