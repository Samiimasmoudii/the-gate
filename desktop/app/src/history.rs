//! What the session files and Claude's own commands say: what a chat is about, which projects you
//! left alone, and how much of your plan is left.

use crate::agents::{self, run};
use crate::collect::utc;
use crate::config;
use crate::state;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HEAD: u64 = 256 * 1024;
const TAIL: u64 = 512 * 1024;
/// Further back, to find your message behind the output of a busy agent.
const SINCE: u64 = 8 * 1024 * 1024;
const RECENT_LIMIT: usize = 12;

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn modified(path: &Path) -> u64 {
    path.metadata().and_then(|m| m.modified()).map(seconds).unwrap_or(0)
}

fn piece(path: &Path, from_end: bool, limit: u64) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    if from_end {
        let length = file.metadata().ok()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(limit))).ok()?;
    }
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// One line of text, cut to a readable length.
fn brief(text: &str) -> Option<String> {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let flat = flat.replace("**", "").replace('`', "");
    if flat.is_empty() {
        return None;
    }
    Some(match flat.char_indices().nth(320) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    })
}

/// The words a person or Claude wrote in one line of a session file. Tool traffic and notes the
/// program added by itself (they start with a tag or a bracket) are left out.
fn words(line: &str, who: &str) -> Option<String> {
    if !line.contains(who) {
        return None;
    }
    let entry: Value = serde_json::from_str(line).ok()?;
    if entry["type"] != who || entry["isMeta"] == true || entry["isSidechain"] == true || entry["isCompactSummary"] == true {
        return None;
    }
    let content = &entry["message"]["content"];
    let text = match content.as_str() {
        Some(text) => text.to_string(),
        None => content.as_array()?.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join(" "),
    };
    let text = text.trim();
    if text.starts_with(['<', '[']) {
        return None;
    }
    brief(text)
}

/// What was last worked out from a session file, with the file's size and time then.
type Seen = HashMap<(&'static str, PathBuf, u64), (u64, SystemTime, Value)>;
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
const SEEN_MOST: usize = 4000;

/// `make`, but only when the file has changed since it was last asked. `extra` stands for whatever
/// else the answer depends on.
pub(crate) fn cached<T: Serialize + serde::de::DeserializeOwned>(kind: &'static str, path: &Path, extra: u64, make: impl FnOnce() -> T) -> T {
    let Ok((size, time)) = path.metadata().and_then(|m| Ok((m.len(), m.modified()?))) else { return make() };
    let key = (kind, path.to_path_buf(), extra);
    let known = SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().get(&key).filter(|k| (k.0, k.1) == (size, time)).map(|k| k.2.clone());
    if let Some(value) = known.and_then(|v| serde_json::from_value(v).ok()) {
        return value;
    }
    let value = make();
    if let Ok(kept) = serde_json::to_value(&value) {
        let mut slot = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let seen = slot.get_or_insert_default();
        if seen.len() >= SEEN_MOST {
            seen.clear();
        }
        seen.insert(key, (size, time, kept));
    }
    value
}

fn mixed(of: impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

pub fn transcript(claude: &Path, id: &str) -> Option<PathBuf> {
    std::fs::read_dir(claude.join("projects")).ok()?.flatten().map(|d| d.path().join(format!("{id}.jsonl"))).find(|p| p.is_file())
}

/// What a session is about: how it began, what you asked last, and Claude's latest words.
pub fn about(path: &Path) -> Value {
    cached("about", path, 0, || read_about(path))
}

fn read_about(path: &Path) -> Value {
    let head = piece(path, false, HEAD).unwrap_or_default();
    let tail = piece(path, true, TAIL).unwrap_or_default();
    let asked = head.lines().find_map(|l| words(l, "user"));
    let latest = tail.lines().rev().find_map(|l| words(l, "assistant"));
    let last_ask = tail.lines().rev().find_map(|l| {
        let entry: Value = serde_json::from_str(l.contains("\"last-prompt\"").then_some(l)?).ok()?;
        brief(entry["lastPrompt"].as_str().filter(|t| !t.trim_start().starts_with(['<', '[']))?)
    });
    json!({ "asked": asked, "last_ask": last_ask.filter(|l| Some(l) != asked.as_ref()), "latest": latest, "active": modified(path),
        "file": path.to_string_lossy(), "cwd": cwd_of(path), "ending": ending(&tail) })
}

// ---------------------------------------------------------------- what you hid and deleted

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Hidden {
    pub title: String,
    pub cwd: String,
    /// The short id, for a background agent.
    pub agent: Option<String>,
    /// When it was hidden. Older lists have none; the list file's own date stands in.
    #[serde(default)]
    pub at: u64,
    /// It was already asking you something when you hid it.
    #[serde(default)]
    pub waiting: bool,
}

/// Only the list on screen is changed. No chat and no file of yours is ever touched.
#[derive(Serialize, Deserialize, Default)]
pub struct Lists {
    /// Chats moved from the current tasks to the recent ones, by session id.
    pub hidden: HashMap<String, Hidden>,
    /// What was deleted from the recent ones (a session id or a folder), and when.
    pub removed: HashMap<String, u64>,
}

fn lists_file() -> PathBuf {
    config::home().join(".local/share/the-gate/lists.json")
}

pub fn lists() -> Lists {
    state::read(&lists_file())
}

fn change(edit: impl FnOnce(&mut Lists)) -> Result<(), String> {
    state::update(&lists_file(), edit).map_err(|e| format!("could not save the list: {e}"))
}

pub fn hide(id: &str, hidden: Hidden) -> Result<(), String> {
    if !agents::valid_id(id) {
        return Err("that is not a session id".into());
    }
    change(|all| {
        all.removed.remove(id);
        all.hidden.insert(id.to_string(), Hidden { at: seconds(SystemTime::now()), ..hidden });
    })
}

/// Puts a hidden chat back among the current tasks.
pub fn unhide(id: &str) -> Result<(), String> {
    change(|all| {
        all.hidden.retain(|key, h| key != id && h.agent.as_deref() != Some(id));
    })
}

/// When you left a chat with /exit, if nothing was said in it since. A background session goes on
/// running after that, so its chat file is the only place that shows you closed it.
pub fn left_at(path: &Path) -> Option<String> {
    cached("left", path, 0, || read_left_at(path))
}

fn read_left_at(path: &Path) -> Option<String> {
    let tail = piece(path, true, TAIL).unwrap_or_default();
    for line in tail.lines().rev() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        if entry["isSidechain"] == true || entry["isMeta"] == true {
            continue;
        }
        if entry["type"] == "assistant" && entry["message"]["model"] != "<synthetic>" {
            return None;
        }
        if entry["type"] != "user" {
            continue;
        }
        let content = &entry["message"]["content"];
        match content.as_str().map(str::trim_start) {
            Some(text) if text.starts_with("<command-") => {
                if ["/exit", "/quit"].iter().any(|c| text.contains(&format!("<command-name>{c}</command-name>"))) {
                    return entry["timestamp"].as_str().map(String::from);
                }
            }
            Some(text) if text.starts_with("<pasted_content") => return None,
            Some(text) if text.starts_with(['<', '[']) => {}
            // Words of yours, or a tool's answer: the chat went on.
            _ => return None,
        }
    }
    None
}

/// The project a chat started outside any has been working on: the one its recent tool calls name
/// most, or else ran in, an edit counting for more. Returns its place in `projects`, each given as
/// (the folder as a command would write it, the folder). `aside` holds notes every agent updates,
/// so it wins only when no other project is in sight.
pub fn worked_in(path: &Path, projects: &[(String, PathBuf)], aside: Option<&Path>) -> Option<usize> {
    cached("worked", path, mixed((projects, aside)), || read_worked_in(path, projects, aside))
}

fn read_worked_in(path: &Path, projects: &[(String, PathBuf)], aside: Option<&Path>) -> Option<usize> {
    const BACK: u64 = 2 * 1024 * 1024;
    let tail = piece(path, true, BACK)?;
    let mut score = vec![0u32; projects.len()];
    for line in tail.lines().filter(|line| line.contains("\"tool_use\"")) {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        if entry["type"] != "assistant" {
            continue;
        }
        let cwd = entry["cwd"].as_str().map(Path::new);
        for block in entry["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use") {
            let edit = matches!(block["name"].as_str(), Some("Edit" | "Write" | "NotebookEdit"));
            // For an edit only the file counts: its new text may mention any project.
            let input = match block["input"]["file_path"].as_str() {
                Some(file) if edit => file.to_string(),
                _ => block["input"].to_string(),
            };
            let named: Vec<usize> = (0..projects.len()).filter(|i| names(&input, &projects[*i].0)).collect();
            let hits = if named.is_empty() {
                let ran = projects.iter().enumerate().filter(|(_, (_, root))| cwd.is_some_and(|c| c.starts_with(root)));
                ran.max_by_key(|(_, (_, root))| root.as_os_str().len()).map(|(i, _)| i).into_iter().collect()
            } else {
                named
            };
            for i in hits {
                score[i] += if edit { 5 } else { 1 };
            }
        }
    }
    let best = |skip: Option<&Path>| {
        (0..projects.len()).filter(|i| score[*i] > 0 && skip != Some(projects[*i].1.as_path())).max_by_key(|i| score[*i])
    };
    best(aside).or_else(|| best(None))
}

/// Whether `text` names this folder, and not merely one whose name begins or ends the same way.
fn names(text: &str, folder: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    text.match_indices(folder).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(part) && !text[at + folder.len()..].chars().next().is_some_and(part)
    })
}

/// The end of the last reply, where the next step or a question usually is.
fn ending(tail: &str) -> Option<String> {
    const KEPT: usize = 1200;
    let text = tail.lines().rev().find_map(|line| {
        let entry: Value = serde_json::from_str(line.contains("\"assistant\"").then_some(line)?).ok()?;
        if entry["type"] != "assistant" || entry["isSidechain"] == true || entry["message"]["model"] == "<synthetic>" {
            return None;
        }
        let blocks = entry["message"]["content"].as_array()?;
        let text = blocks.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n");
        let text = text.trim().replace("**", "").replace('`', "");
        (!text.is_empty()).then_some(text)
    })?;
    Some(match text.char_indices().rev().nth(KEPT - 1) {
        Some((start, _)) if start > 0 => format!("…{}", &text[start..]),
        _ => text,
    })
}

/// Whether you wrote in a chat after `since` (UTC). With `answers`, a reply to a question it asked
/// through one of its tools counts too. What the program writes by itself never counts.
fn wrote_since(path: &Path, since: &str, answers: bool) -> bool {
    cached("wrote", path, mixed((since, answers)), || read_wrote_since(path, since, answers))
}

fn read_wrote_since(path: &Path, since: &str, answers: bool) -> bool {
    let tail = piece(path, true, SINCE).unwrap_or_default();
    tail.lines().rev().filter(|line| line.contains("\"user\"")).any(|line| {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { return false };
        if entry["type"] != "user" || !entry["timestamp"].as_str().and_then(|t| t.get(..19)).is_some_and(|t| t > since) {
            return false;
        }
        let content = &entry["message"]["content"];
        let replied = content.as_array().is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_result"));
        let pasted = content.as_str().is_some_and(|t| t.starts_with("<pasted_content"));
        words(line, "user").is_some() || pasted || (answers && replied)
    })
}

/// A hidden chat comes back when you write in it again, or when it starts asking you something it
/// was not already asking when you hid it. Returns the ids that came back.
pub fn returning(claude: &Path, tasks: &[Value]) -> Vec<String> {
    let all = lists();
    let listed = std::fs::metadata(lists_file()).map(|m| m.modified().map(seconds).unwrap_or(0)).unwrap_or(0);
    let back: Vec<String> = tasks
        .iter()
        .filter_map(|t| {
            let id = t["id"].as_str()?;
            let hidden = all.hidden.get(id)?;
            let since = utc(if hidden.at > 0 { hidden.at } else { listed });
            (comes_back(hidden, t["state"] == "waiting") || transcript(claude, id).is_some_and(|p| utc(modified(&p)) > since && wrote_since(&p, &since, hidden.waiting)))
                .then(|| id.to_string())
        })
        .collect();
    if !back.is_empty() {
        let _ = change(|all| all.hidden.retain(|id, _| !back.contains(id)));
    }
    back
}

fn comes_back(hidden: &Hidden, waiting_now: bool) -> bool {
    waiting_now && !hidden.waiting
}

pub fn remove(key: &str) -> Result<(), String> {
    change(|all| {
        all.removed.insert(key.to_string(), seconds(SystemTime::now()));
    })
}

/// Takes back a delete.
pub fn restore(key: &str) -> Result<(), String> {
    change(|all| {
        all.removed.remove(key);
    })
}

/// Deleted entries stay away until there is something newer in them.
fn is_removed(lists: &Lists, key: &str, last: u64) -> bool {
    lists.removed.get(key).is_some_and(|at| last <= *at)
}

/// The chats you hid, as entries of the recent list.
fn hidden_entries(claude: &Path, lists: &Lists, open: &[String]) -> Vec<(u64, Value)> {
    lists
        .hidden
        .iter()
        .filter_map(|(id, h)| {
            let last = transcript(claude, id).map(|p| modified(&p)).unwrap_or(0);
            if is_removed(lists, id, last) {
                return None;
            }
            let about = transcript(claude, id).map(|p| about(&p)).unwrap_or(Value::Null);
            let entry = json!({ "name": h.title, "path": h.cwd, "last": last, "session": id, "agent": h.agent,
                "open": open.contains(id), "key": id, "about": about, "exists": Path::new(&h.cwd).is_dir() });
            Some((last, entry))
        })
        .collect()
}

// ---------------------------------------------------------------- recent projects

/// Folders that only hold temporary or internal work.
fn is_passing(path: &Path) -> bool {
    path == config::home() || path.starts_with("/tmp") || path.starts_with(config::home().join(".config")) || !path.is_dir()
}

/// An agent's own worktree belongs to the project it was made from.
fn project_root(cwd: &str) -> PathBuf {
    PathBuf::from(cwd.split("/.claude/worktrees/").next().unwrap_or(cwd))
}

fn cwd_of(path: &Path) -> Option<String> {
    cached("cwd", path, 0, || read_cwd_of(path))
}

fn read_cwd_of(path: &Path) -> Option<String> {
    piece(path, false, HEAD)?.lines().find_map(|l| {
        let entry: Value = serde_json::from_str(l.contains("\"cwd\"").then_some(l)?).ok()?;
        entry["cwd"].as_str().map(String::from)
    })
}

fn checked_file() -> PathBuf {
    config::home().join(".local/share/the-gate/checked.json")
}

fn checked() -> HashMap<String, u64> {
    state::read(&checked_file())
}

/// Remembers that you opened a project from The Gate.
pub fn mark(path: &Path) {
    let done = state::update::<HashMap<String, u64>>(&checked_file(), |all| {
        all.insert(project_root(&path.to_string_lossy()).to_string_lossy().into_owned(), seconds(SystemTime::now()));
    });
    if let Err(e) = done {
        eprintln!("the-gate: {e}");
    }
}

/// Projects you worked in that have no session open now, the longest left alone first.
pub fn projects(claude: &Path, open: &[PathBuf], open_ids: &[String]) -> Vec<Value> {
    let lists = lists();
    let mut found: HashMap<PathBuf, (u64, String)> = HashMap::new();
    for dir in std::fs::read_dir(claude.join("projects")).into_iter().flatten().flatten() {
        let newest = std::fs::read_dir(dir.path())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
            .max_by_key(|p| modified(p));
        let Some(newest) = newest else { continue };
        let Some(cwd) = cwd_of(&newest) else { continue };
        let root = project_root(&cwd);
        let Some(id) = newest.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|id| agents::valid_id(id)) else { continue };
        if lists.hidden.contains_key(&id) || is_passing(&root) || open.iter().any(|o| project_root(&o.to_string_lossy()) == root) {
            continue;
        }
        let last = modified(&newest);
        let entry = found.entry(root).or_insert((0, String::new()));
        if last > entry.0 {
            *entry = (last, id);
        }
    }
    let seen = checked();
    let mut list: Vec<(u64, Value)> = found
        .into_iter()
        .filter(|(root, (last, _))| !is_removed(&lists, &root.to_string_lossy(), *last))
        .map(|(root, (last, session))| {
            let path = root.to_string_lossy().into_owned();
            let last = last.max(seen.get(&path).copied().unwrap_or(0));
            let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
            (last, json!({ "name": name, "path": path, "last": last, "session": session, "key": path }))
        })
        .collect();
    list.sort_by_key(|(last, _)| *last);
    list.truncate(RECENT_LIMIT);
    for (_, entry) in &mut list {
        if let Some(path) = entry["session"].as_str().and_then(|id| transcript(claude, id)) {
            entry["about"] = about(&path);
        }
    }
    list.extend(hidden_entries(claude, &lists, open_ids));
    list.sort_by_key(|(last, _)| *last);
    list.into_iter().map(|(_, p)| p).collect()
}

// ---------------------------------------------------------------- plan limits

const FRESH: Duration = Duration::from_secs(300);

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Limits {
    /// Share used, 0 to 1, and when it resets.
    pub session: Option<(f64, String)>,
    pub week: Option<(f64, String)>,
}

static LIMITS: Mutex<Option<(Instant, Limits)>> = Mutex::new(None);

/// Reads "Current session: 26% used · ... · resets Dec 22, 6:10pm (Zone)".
fn limit_in(text: &str, label: &str) -> Option<(f64, String)> {
    let line = text.lines().find(|l| l.trim_start().starts_with(label))?;
    let used: f64 = line.split(':').nth(1)?.split('%').next()?.trim().parse().ok()?;
    let resets = line.split("resets ").nth(1).map(|r| r.split(" (").next().unwrap_or(r).trim().to_string()).unwrap_or_default();
    Some(((used / 100.0).clamp(0.0, 1.0), resets))
}

fn ask_claude() -> Limits {
    let mut command = Command::new(agents::claude());
    // Claude's own usage report. It reads nothing for us that it would not show you.
    command.args(["-p", "--no-session-persistence", "/usage"]).current_dir(config::home());
    for name in ["CLAUDECODE", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_ENTRYPOINT"] {
        command.env_remove(name);
    }
    match run(command, Duration::from_secs(20)) {
        Ok(out) => Limits { session: limit_in(&out.stdout, "Current session"), week: limit_in(&out.stdout, "Current week") },
        Err(_) => Limits::default(),
    }
}

/// Asks now and waits: up to twenty seconds. For the command line, which prints once.
pub fn prime_limits() {
    let new = ask_claude();
    *LIMITS.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), new));
}

/// The plan limits, asked for at most every five minutes. It never waits: until the first answer is
/// there, there are none.
pub fn limits() -> Limits {
    let mut slot = LIMITS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, limits)) = slot.as_ref() {
        if at.elapsed() <= FRESH {
            return limits.clone();
        }
    }
    let known = slot.as_ref().map(|(_, limits)| limits.clone()).unwrap_or_default();
    *slot = Some((Instant::now(), known.clone()));
    std::thread::spawn(prime_limits);
    known
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_file_is_read_again_only_when_it_changed() {
        let file = std::env::temp_dir().join(format!("gate-cache-{}.jsonl", std::process::id()));
        std::fs::write(&file, "a").unwrap();
        let ask = |answer: u32| cached("test", &file, 0, || answer);
        assert_eq!((ask(1), ask(2)), (1, 1));
        std::fs::write(&file, "ab").unwrap();
        assert_eq!(ask(3), 3);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(ask(4), 4);
    }

    #[test]
    fn usage_report_is_read() {
        let text = "Current session: 26% used · 2h of 5h · resets Jan 2, 6:10pm (Europe/Paris)\nCurrent week (all models): 5% used · resets Jan 8, 8pm (UTC)\n";
        assert_eq!(limit_in(text, "Current session"), Some((0.26, "Jan 2, 6:10pm".into())));
        assert_eq!(limit_in(text, "Current week"), Some((0.05, "Jan 8, 8pm".into())));
        assert_eq!(limit_in("nothing", "Current week"), None);
    }

    #[test]
    fn deleted_until_something_newer() {
        let mut lists = Lists::default();
        lists.removed.insert("/a".into(), 100);
        assert!(is_removed(&lists, "/a", 100));
        assert!(!is_removed(&lists, "/a", 101));
        assert!(!is_removed(&lists, "/b", 1));
    }

    #[test]
    fn only_real_words_count() {
        let said = r#"{"type":"user","message":{"content":"Fix the **login** page"}}"#;
        assert_eq!(words(said, "user").as_deref(), Some("Fix the login page"));
        assert_eq!(words(r#"{"type":"user","message":{"content":"<note>added</note>"}}"#, "user"), None);
        assert_eq!(words(r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"x"}]}}"#, "user"), None);
        assert_eq!(project_root("/a/b/.claude/worktrees/x"), PathBuf::from("/a/b"));
    }

    #[test]
    fn a_chat_belongs_to_the_project_it_works_on() {
        let projects: Vec<(String, PathBuf)> = ["projects/shop", "projects/shop-web", "notes"].iter().map(|p| (p.to_string(), Path::new("/h").join(p))).collect();
        let file = std::env::temp_dir().join(format!("gate-worked-{}.jsonl", std::process::id()));
        let found = |calls: &[(&str, &str, &str, &str)]| {
            let lines: Vec<String> = calls
                .iter()
                .map(|(tool, key, value, cwd)| json!({ "type": "assistant", "cwd": cwd, "message": { "content": [{ "type": "tool_use", "name": tool, "input": { (*key): value } }] } }).to_string())
                .collect();
            std::fs::write(&file, lines.join("\n")).unwrap();
            worked_in(&file, &projects, Some(Path::new("/h/notes")))
        };
        let read = ("Bash", "command", "cat ~/projects/shop/README.md", "/h");
        assert_eq!(found(&[read]), Some(0));
        assert_eq!(found(&[read, read, ("Edit", "file_path", "/h/projects/shop-web/a.js", "/h")]), Some(1));
        // The notes every agent updates do not decide it, unless there is nothing else.
        let note = ("Edit", "file_path", "/h/notes/projects/shop.md", "/h");
        assert_eq!(found(&[read, note, note]), Some(0));
        assert_eq!(found(&[note]), Some(2));
        // A command run inside a project counts, though it does not name it.
        assert_eq!(found(&[("Bash", "command", "make", "/h/projects/shop-web/src")]), Some(1));
        assert_eq!(found(&[("Bash", "command", "ls", "/h")]), None);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_chat_you_left_is_closed() {
        let file = std::env::temp_dir().join(format!("gate-left-{}.jsonl", std::process::id()));
        let left = |lines: &[&str]| {
            std::fs::write(&file, lines.join("\n")).unwrap();
            left_at(&file)
        };
        let reply = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Done."}]}}"#;
        let exit = r#"{"type":"user","timestamp":"2026-01-01T12:00:00.000Z","message":{"content":"<command-name>/exit</command-name>"}}"#;
        let output = r#"{"type":"user","message":{"content":"<local-command-stdout></local-command-stdout>"}}"#;
        let again = r#"{"type":"user","message":{"content":"one more thing"}}"#;
        assert_eq!(left(&[reply, exit, output]).as_deref(), Some("2026-01-01T12:00:00.000Z"));
        assert_eq!(left(&[reply]), None);
        assert_eq!(left(&[reply, exit, again]), None);
        assert_eq!(left(&[exit, reply]), None);
        std::fs::remove_file(&file).unwrap();

        assert_eq!(ending(reply).as_deref(), Some("Done."));
        let long = format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{}the end"}}]}}}}"#, "x".repeat(2000));
        let cut = ending(&long).unwrap();
        assert!(cut.starts_with('…') && cut.ends_with("the end") && cut.chars().count() == 1201);
    }

    #[test]
    fn a_hidden_chat_stays_hidden_until_something_new() {
        let asking = Hidden { waiting: true, ..Hidden::default() };
        assert!(!comes_back(&asking, true));
        assert!(comes_back(&Hidden::default(), true));
        assert!(!comes_back(&Hidden::default(), false));

        let file = std::env::temp_dir().join(format!("gate-hidden-{}.jsonl", std::process::id()));
        let at = "2026-01-01T12:00:00";
        let check = |line: &str, answers| {
            std::fs::write(&file, line).unwrap();
            wrote_since(&file, at, answers)
        };
        assert!(check(r#"{"type":"user","timestamp":"2026-01-01T12:00:05.000Z","message":{"content":"go on"}}"#, false));
        assert!(!check(r#"{"type":"user","timestamp":"2026-01-01T11:59:00.000Z","message":{"content":"go on"}}"#, false));
        assert!(!check(r#"{"type":"assistant","timestamp":"2026-01-01T12:00:05.000Z","message":{"content":"done"}}"#, false));
        assert!(!check(r#"{"type":"user","timestamp":"2026-01-01T12:00:05.000Z","message":{"content":"<command-name>/exit</command-name>"}}"#, false));
        let answer = r#"{"type":"user","timestamp":"2026-01-01T12:00:05.000Z","message":{"content":[{"type":"tool_result","content":"yes"}]}}"#;
        assert!(!check(answer, false));
        assert!(check(answer, true));
        std::fs::remove_file(file).unwrap();
    }
}
