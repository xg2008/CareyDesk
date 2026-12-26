//! The threads of T3 Code, from the database it keeps on this computer. Nothing is written there.
use crate::sqlite::Db;
use smooth_core::agents::Row;
use std::ffi::CStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The folder of T3 Code.
pub fn root() -> Option<PathBuf> {
    std::env::var_os("T3CODE_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".t3")))
}
fn database(root: &Path) -> PathBuf {
    root.join(r"userdata\statev2.sqlite")
}

/// Changes whenever something was written, and costs next to nothing to ask for. `None` when T3 Code has
/// not been used on this computer.
pub fn stamp(root: &Path) -> Option<(u64, SystemTime)> {
    let db = database(root);
    // New entries go to a second file first, which is not there while the program is closed. The time
    // in the folder lags behind, only an open file tells the real one.
    let m = File::open(db.with_extension("sqlite-wal")).or_else(|_| File::open(&db)).ok()?.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Only what has moved in the last days, and of a conversation nothing but its title.
const THREADS: &CStr = c"
SELECT t.thread_id, t.title,
  (SELECT p.title FROM projection_projects p WHERE p.project_id = t.project_id),
  CASE json_extract(t.payload_json, '$.lineage.relationshipToParent')
    WHEN 'subagent' THEN json_extract(t.payload_json, '$.lineage.parentThreadId') END,
  r.run_id, r.status,
  EXISTS (SELECT 1 FROM orchestration_v2_projection_runs q WHERE q.thread_id = t.thread_id AND q.status = 'queued'),
  (SELECT q.kind FROM orchestration_v2_projection_runtime_requests q
    WHERE q.thread_id = t.thread_id AND q.status = 'pending' ORDER BY q.created_at DESC LIMIT 1),
  (SELECT json_extract(p.payload_json, '$.pendingBackgroundTasks') FROM orchestration_v2_projection_provider_threads p
    WHERE p.provider_thread_id = t.active_provider_thread_id)
FROM orchestration_v2_projection_threads t
LEFT JOIN orchestration_v2_projection_runs r ON r.run_id = (
  SELECT l.run_id FROM orchestration_v2_projection_runs l
  WHERE l.thread_id = t.thread_id AND l.status <> 'queued' ORDER BY l.ordinal DESC LIMIT 1)
WHERE t.updated_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ?1 || ' days')
  AND t.archived_at IS NULL AND t.deleted_at IS NULL";

/// `None` when there is no such database, or one of a version this does not understand.
pub fn read(root: &Path) -> Option<Vec<Row>> {
    let rows = Db::open(&database(root))?.rows(THREADS, 2)?;
    let row = |v: Vec<String>| {
        let [id, title, project, parent, run, status, queued, request, background] = <[String; 9]>::try_from(v).ok()?;
        Some(Row { id, title, project, parent, run, status, queued: queued == "1", request, background })
    };
    rows.into_iter().map(row).collect()
}

/// The address that shows a thread in T3 Code.
pub fn link(root: &Path, thread: &str) -> Option<String> {
    let env = std::fs::read_to_string(root.join(r"userdata\environment-id")).ok()?;
    let e = smooth_core::search::encode;
    Some(format!("t3code://threads/{}/{}", e(env.trim()), e(thread)))
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectThread {
    pub id: String,
    pub title: String,
    pub link: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectThreads {
    pub app: String,
    pub project_id: String,
    pub title: String,
    pub folder: String,
    pub threads: Vec<ProjectThread>,
}

const PROJECTS_SQL: &CStr = c"
SELECT p.project_id, p.title, COALESCE(p.workspace_root, '')
FROM projection_projects p
WHERE p.deleted_at IS NULL AND p.archived_at IS NULL
ORDER BY COALESCE(p.pinned_at, '') DESC, p.updated_at DESC
LIMIT 24";

const PROJECT_THREADS_SQL: &CStr = c"
SELECT t.thread_id, t.project_id, t.title, COALESCE(t.updated_at, '')
FROM orchestration_v2_projection_threads t
WHERE t.archived_at IS NULL AND t.deleted_at IS NULL
  AND COALESCE(json_extract(t.payload_json, '$.lineage.relationshipToParent'), '') <> 'subagent'
ORDER BY t.updated_at DESC
LIMIT 120";

/// Reads all active T3 Code projects together with their top-level threads and direct links.
pub fn read_projects_and_threads(root: &Path) -> Vec<ProjectThreads> {
    let Some(db) = Db::open(&database(root)) else { return Vec::new() };
    let proj_rows = db.rows(PROJECTS_SQL, 0).unwrap_or_default();
    let thread_rows = db.rows(PROJECT_THREADS_SQL, 0).unwrap_or_default();

    let mut by_proj: std::collections::HashMap<String, Vec<ProjectThread>> = std::collections::HashMap::new();
    for r in thread_rows {
        let Ok([tid, pid, title, updated_at]) = <[String; 4]>::try_from(r) else { continue };
        if title.trim().is_empty() {
            continue;
        }
        let jump = link(root, &tid).unwrap_or_default();
        let entry = by_proj.entry(pid).or_default();
        if entry.len() < 8 {
            entry.push(ProjectThread { id: tid, title, link: jump, updated_at });
        }
    }

    let mut out = Vec::new();
    for r in proj_rows {
        let Ok([pid, title, folder]) = <[String; 3]>::try_from(r) else { continue };
        let threads = by_proj.remove(&pid).unwrap_or_default();
        if threads.is_empty() && folder.is_empty() {
            continue;
        }
        out.push(ProjectThreads { app: "T3 Code".into(), project_id: pid, title, folder, threads });
    }
    out
}
