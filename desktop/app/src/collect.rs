//! Reads what the window shows. Demo mode returns the invented files; live mode reads this machine.

use crate::agents::{self, run};
use crate::history;
use crate::mapgen;
use crate::config::{self, Config, Guard, Service};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// The demo files are built into the program, so it runs from anywhere.
const SAMPLE: &str = include_str!("../../demo/sample-data.json");
const DEMO_SHOP: &str = include_str!("../../examples/demo-shop/.gate/map.toml");

pub fn demo() -> Result<Value, String> {
    let sample: Value = serde_json::from_str(SAMPLE).map_err(|e| e.to_string())?;
    let demo_shop: toml::Value = toml::from_str(DEMO_SHOP).map_err(|e| e.to_string())?;
    Ok(json!({ "mode": "demo", "core_name": config::CORE_NAME, "sample": sample, "maps": { "demo-shop": demo_shop } }))
}

pub fn snapshot(config: &Config) -> Result<Value, String> {
    if config.mode != "live" {
        let mut sample = demo()?;
        sample["core_name"] = json!(config.core_name());
        sample["voice_on"] = json!(config.voice.enabled);
        return Ok(sample);
    }
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| config::home().join(".claude"));
    let notes = (!config.notes.is_empty()).then(|| config::expand(&config.notes));
    let projects = projects(&config.projects, notes.as_deref());
    let named = written_as(&projects);
    let aside = notes.as_deref().and_then(|n| n.canonicalize().ok());
    let read = tasks(&claude, &projects, &named, aside.as_deref());
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (tasks, trouble) = keep_last_good(&mut LAST_TASKS.lock().unwrap_or_else(|e| e.into_inner()), read, now);
    let services: Vec<(String, &'static str)> = config.services.iter().map(|s| (service_name(s), service_state(s))).collect();
    let disk = disk(&config::home());

    let mut machine = Map::new();
    if let Some((total, available)) = std::fs::read_to_string("/proc/meminfo").ok().and_then(|t| meminfo(&t)) {
        machine.insert("memory".into(), json!(share(total - available, total)));
        machine.insert("memory_note".into(), json!(format!("{} of {}", size(total - available), size(total))));
    }
    if let Some((used, free)) = disk {
        machine.insert("disk".into(), json!(share(used, used + free)));
        machine.insert("disk_note".into(), json!(format!("{} free", size(free))));
    }

    let mut usage = Map::new();
    let limits = history::limits();
    if let Some((used, resets)) = limits.session {
        usage.insert("five_hours".into(), json!(used));
        usage.insert("five_hours_resets".into(), json!(resets));
    }
    if let Some((used, resets)) = limits.week {
        usage.insert("week".into(), json!(used));
        usage.insert("week_resets".into(), json!(resets));
    }
    if let Some(tokens) = tokens_today(&claude.join("projects")) {
        usage.insert("tokens_today".into(), json!(tokens));
        usage.insert("note".into(), json!("Today: input, output and cache writes"));
    }

    let open: Vec<PathBuf> = tasks.iter().filter(|t| is_open(t)).filter_map(|t| t["cwd"].as_str().map(PathBuf::from)).collect();
    let open_ids: Vec<String> = tasks.iter().filter(|t| is_open(t)).filter_map(|t| t["id"].as_str().map(String::from)).collect();
    // A chat you hid leaves the current tasks until something new happens in it.
    let back = history::returning(&claude, &tasks);
    let hidden = history::lists().hidden;
    let tasks: Vec<Value> = tasks
        .into_iter()
        .map(|mut t| {
            if t["id"].as_str().is_some_and(|id| back.iter().any(|b| b == id)) {
                t["returned"] = json!(true);
            }
            t
        })
        .collect();
    let tasks: Vec<Value> = tasks.into_iter().filter(|t| !t["id"].as_str().is_some_and(|id| hidden.contains_key(id))).collect();
    let mut recent = history::projects(&claude, &open, &open_ids);
    // An old chat listed there may have been started outside its project too.
    for entry in &mut recent {
        let outside = !entry["path"].as_str().is_some_and(|p| projects.iter().any(|q| Path::new(p).starts_with(&q.root)));
        let chat = entry["session"].as_str().filter(|_| outside).and_then(|id| history::transcript(&claude, id));
        if let Some(i) = chat.and_then(|t| history::worked_in(&t, &named, aside.as_deref())) {
            entry["model"] = json!(projects[i].name);
            entry["folder"] = json!(projects[i].root.to_string_lossy());
        }
    }
    let notifications = notifications(&services, &failed_units(), disk);
    let described: Vec<Value> = config.services.iter().zip(&services).map(|(s, (name, state))| describe(s, name, state)).collect();
    let status: Vec<Value> = described.iter().zip(&config.services).filter(|(_, s)| !s.panel && s.note.is_none()).map(|(d, _)| d.clone()).collect();
    let note = described.iter().zip(&config.services).find_map(|(d, s)| {
        let mut d = d.clone();
        d["note"] = newest_note(s.note.as_deref()?).unwrap_or(Value::Null);
        Some(d)
    });
    let panels: Vec<Value> = described.iter().zip(&config.services).filter(|(_, s)| s.panel).map(|(d, s)| {
        let mut d = d.clone();
        if let Some(unit) = &s.unit {
            d["log"] = json!(unit_log(unit, 5));
        }
        d
    }).collect();
    let guard = config.guard.as_ref().filter(|g| g.port > 0).map(guard_state);
    let all = overview(&projects);
    let mut maps: Map<String, Value> = projects.into_iter().map(|p| (p.name, p.map)).collect();
    if let Some(all) = all {
        maps.insert(OVERVIEW.into(), all);
    }
    Ok(json!({
        "mode": "live",
        "core_name": config.core_name(),
        "voice_on": config.voice.enabled,
        "sample": { "tasks": tasks, "tasks_error": trouble, "notifications": notifications, "status": status, "usage": usage, "machine": machine, "projects": recent, "panels": panels, "guard": guard, "note": note },
        "maps": maps,
    }))
}

// ---------------------------------------------------------------- projects and maps

struct Project {
    name: String,
    root: PathBuf,
    map: Value,
}

/// The model for a chat that is not working in any project: all of them, four to a row.
pub(crate) const OVERVIEW: &str = "All projects";

fn overview(projects: &[Project]) -> Option<Value> {
    let layers: Vec<String> = (0..projects.len().div_ceil(4)).map(|row| format!("Row {}", row + 1)).collect();
    let parts: Vec<Value> = projects
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let parts = p.map["part"].as_array();
            let about = p.map["about"].as_str().map(String::from).unwrap_or_else(|| format!("{} parts", parts.map_or(0, Vec::len)));
            let kind = parts.and_then(|a| a.first()).and_then(|a| a["kind"].as_str()).unwrap_or("store");
            json!({ "id": p.name, "name": p.name, "kind": kind, "layer": layers[i / 4], "does": about, "files": [] })
        })
        .collect();
    (!parts.is_empty()).then(|| json!({ "about": "Not working in a project yet, so here are all of yours.", "layers": layers, "part": parts }))
}

/// Each project's folder as a command would write it: from the home folder where it is inside.
fn written_as(projects: &[Project]) -> Vec<(String, PathBuf)> {
    let home = config::home();
    projects.iter().map(|p| (p.root.strip_prefix(&home).unwrap_or(&p.root).to_string_lossy().into_owned(), p.root.clone())).collect()
}

/// The map of one project: the one saved with your notes, else the project's own `.gate/map.toml`.
/// With a notes folder, a project that has neither gets one drawn and saved there.
fn map_of(root: &Path, name: &str, notes: Option<&Path>) -> Option<Value> {
    let saved = notes.map(|n| n.join("maps").join(format!("{name}.toml")));
    let read = |file: &Path| std::fs::read_to_string(file).ok().and_then(|t| read_map(&t));
    // A map still marked as drawn follows the folders, so a new project is not stuck as it first was.
    if let Some(file) = saved.as_deref() {
        if let Some(old) = std::fs::read_to_string(file).ok().filter(|t| t.starts_with(mapgen::DRAWN)) {
            let text = mapgen::draw(root);
            if text != old {
                mapgen::redraw(file, &text);
            }
            return read_map(&text);
        }
    }
    if let Some(map) = saved.as_deref().and_then(read).or_else(|| read(&root.join(".gate/map.toml"))) {
        return Some(map);
    }
    // A second working copy of a repository has `.git` as a file; its project is drawn already.
    let file = saved.filter(|f| !f.exists() && !root.join(".git").is_file())?;
    let text = mapgen::draw(root);
    mapgen::save(&file, &text);
    read_map(&text)
}

/// Every folder matching the configured patterns that has a map.
fn projects(patterns: &[String], notes: Option<&Path>) -> Vec<Project> {
    let mut found: Vec<Project> = Vec::new();
    for dir in patterns.iter().flat_map(|p| folders(&config::expand(p))) {
        let Ok(root) = dir.canonicalize() else { continue };
        let Some(name) = root.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        if found.iter().any(|p| p.name == name) {
            continue;
        }
        let Some(map) = map_of(&root, &name, notes) else { continue };
        found.push(Project { name, root, map });
    }
    found
}

/// A map, only if it has the fields the screen needs.
fn read_map(text: &str) -> Option<Value> {
    let map = serde_json::to_value(toml::from_str::<toml::Value>(text).ok()?).ok()?;
    let strings = |v: &Value| v.as_array().is_some_and(|a| a.iter().all(Value::is_string));
    let part = |p: &Value| {
        ["id", "name", "kind", "layer"].iter().all(|k| p[*k].is_string())
            && strings(&p["files"])
            && (p["talks_to"].is_null() || strings(&p["talks_to"]))
            && map["layers"].as_array().is_some_and(|l| l.contains(&p["layer"]))
            && (p["look"].is_null() || (p["look"]["url"].is_string() && p["look"]["focus"].is_string()))
    };
    (strings(&map["layers"]) && map["part"].as_array().is_some_and(|a| a.iter().all(part))).then_some(map)
}

/// The folders matching a path pattern. Hidden folders must be named to be matched.
fn folders(pattern: &Path) -> Vec<PathBuf> {
    let mut found = vec![PathBuf::new()];
    for component in pattern.components() {
        let part = component.as_os_str().to_string_lossy().into_owned();
        if !part.contains(['*', '?']) {
            found.iter_mut().for_each(|p| p.push(component));
            continue;
        }
        found = found
            .iter()
            .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
            .filter(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                !name.starts_with('.') && segment_matches(&part, &name)
            })
            .map(|e| e.path())
            .collect();
    }
    found.retain(|p| p.is_dir());
    found.sort();
    found
}

// ---------------------------------------------------------------- globs

/// `*` and `?` within one path segment.
fn segment_matches(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < t.len() {
        if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if i < p.len() && (p[i] == '?' || p[i] == t[j]) {
            i += 1;
            j += 1;
        } else if let Some((at, from)) = star {
            i = at + 1;
            j = from + 1;
            star = Some((at, from + 1));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// A glob relative to a project root: `**` is any number of folders, and a final `/` means everything inside.
fn glob_matches(pattern: &str, path: &str) -> bool {
    fn go(pattern: &[&str], path: &[&str]) -> bool {
        match pattern.split_first() {
            None => path.is_empty(),
            Some((&"**", rest)) if rest.is_empty() => true,
            Some((&"**", rest)) => (0..path.len()).any(|skip| go(rest, &path[skip..])),
            Some((first, rest)) => path.split_first().is_some_and(|(p, more)| segment_matches(first, p) && go(rest, more)),
        }
    }
    let inside = pattern.ends_with('/');
    let mut parts: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    if inside {
        parts.push("**");
    }
    parts.dedup_by(|a, b| *a == "**" && *b == "**");
    go(&parts, &path.split('/').filter(|s| !s.is_empty()).collect::<Vec<_>>())
}

/// The part a file belongs to: of the globs that match, the one that spells out the most.
fn part_of<'a>(map: &'a Value, file: &str) -> Option<&'a str> {
    let mut best: Option<((usize, usize), &str)> = None;
    for part in map["part"].as_array()? {
        for glob in part["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !glob_matches(glob, file) {
                continue;
            }
            let wild = glob.matches(['*', '?']).count();
            let score = (glob.chars().count() - wild, usize::MAX - wild);
            if let Some(id) = part["id"].as_str() {
                if best.map_or(true, |(s, _)| score > s) {
                    best = Some((score, id));
                }
            }
        }
    }
    best.map(|(_, id)| id)
}

// ---------------------------------------------------------------- git

const MAX_FILES: usize = 60;

/// Uncommitted files under `cwd`'s repository: (path, is new).
fn changed_files(cwd: &Path, root: Option<&Path>) -> Vec<(String, bool)> {
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        // Read only: take no locks away from a working agent, and run no helper named by the repository.
        command.arg("-C").arg(cwd).args(["--no-optional-locks", "-c", "core.fsmonitor=false"]).args(args);
        run(command, Duration::from_secs(2)).ok().filter(|o| o.ok).map(|o| o.stdout)
    };
    let Some(top) = git(&["rev-parse", "--show-toplevel"]) else { return Vec::new() };
    let Some(status) = git(&["status", "--porcelain", "-z", "--untracked-files=all"]) else { return Vec::new() };
    // A project may be one folder of a larger repository; its map counts paths from that folder.
    let prefix = root
        .and_then(|r| r.strip_prefix(top.trim_end_matches('\n')).ok())
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
        .map(|p| p + "/");
    porcelain(&status)
        .into_iter()
        .filter_map(|(path, new)| match &prefix {
            Some(prefix) => path.strip_prefix(prefix.as_str()).map(|p| (p.to_string(), new)),
            None => Some((path, new)),
        })
        // Other agents' working copies are not this session's changes.
        .filter(|(path, _)| !path.starts_with(".claude/"))
        .take(MAX_FILES)
        .collect()
}

/// Reads `git status --porcelain -z`.
fn porcelain(text: &str) -> Vec<(String, bool)> {
    let mut files = Vec::new();
    let mut entries = text.split('\0');
    while let Some(entry) = entries.next() {
        let (Some(code), Some(path)) = (entry.get(..2), entry.get(3..)) else { continue };
        // A rename or copy is followed by the old name.
        if code.contains(['R', 'C']) {
            entries.next();
        }
        files.push((path.to_string(), code == "??" || code.starts_with('A')));
    }
    files
}

// ---------------------------------------------------------------- sessions

/// How long a finished session stays on screen.
const DONE_FOR: Duration = Duration::from_secs(24 * 3600);
const MAX_DONE: usize = 5;
const DONE: u8 = 4; // the last place in the list

fn is_open(task: &Value) -> bool {
    !["done", "stopped", "closed"].iter().any(|s| task["state"] == *s)
}

/// The screen's state for what `claude agents --json` says about a session.
fn state_of(session: &Value) -> &'static str {
    // Background sessions have a `state`, interactive ones a `status`. A finished session that was
    // given more to do reports both, and then being busy is what counts.
    if session["status"] == "busy" {
        return "working";
    }
    match session["state"].as_str().or_else(|| session["status"].as_str()).unwrap_or("") {
        "busy" | "working" | "running" => "working",
        "done" | "completed" | "finished" => "done",
        "failed" | "stopped" | "killed" | "error" => "stopped",
        // It asked something and cannot go on without you.
        "blocked" | "waiting" | "needs_input" => "waiting",
        _ if session["waitingFor"].is_string() => "waiting",
        // Open, finished its turn, nothing asked.
        _ => "idle",
    }
}

fn text(value: &Value, limit: usize) -> Option<String> {
    let line = value.as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        None
    } else if line.chars().count() > limit {
        Some(line.chars().take(limit).collect::<String>() + "...")
    } else {
        Some(line)
    }
}

fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// The last list that could be read, and when (seconds since 1970).
type Kept = Option<(u64, Vec<Value>)>;
static LAST_TASKS: Mutex<Kept> = Mutex::new(None);

/// A list that cannot be read is not an empty list: the last good one stays, with what went wrong
/// and how old it is.
fn keep_last_good(kept: &mut Kept, read: Result<Vec<Value>, String>, now: u64) -> (Vec<Value>, Value) {
    match read {
        Ok(tasks) => {
            *kept = Some((now, tasks.clone()));
            (tasks, Value::Null)
        }
        Err(message) => {
            let as_of = kept.as_ref().map(|(at, _)| *at);
            let tasks = kept.as_ref().map(|(_, tasks)| tasks.clone()).unwrap_or_default();
            (tasks, json!({ "message": message, "as_of": as_of }))
        }
    }
}

/// What `claude agents --json` answered, or why it could not be used.
fn sessions() -> Result<Vec<Value>, String> {
    let mut command = Command::new(agents::claude());
    command.args(["agents", "--json", "--all"]);
    let out = run(command, Duration::from_secs(4)).map_err(|e| format!("claude agents: {e}"))?;
    if !out.ok {
        let why = out.stderr.lines().chain(out.stdout.lines()).find(|l| !l.trim().is_empty()).unwrap_or("it failed");
        return Err(format!("claude agents: {}", why.trim().chars().take(160).collect::<String>()));
    }
    serde_json::from_str(&out.stdout).map_err(|_| "claude agents gave an answer that could not be read".to_string())
}

fn tasks(claude: &Path, projects: &[Project], named: &[(String, PathBuf)], aside: Option<&Path>) -> Result<Vec<Value>, String> {
    let sessions = sessions()?;

    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let recent = utc(now.saturating_sub(DONE_FOR.as_secs()));
    let mut files_in: HashMap<(PathBuf, Option<PathBuf>), Vec<(String, bool)>> = HashMap::new();
    let mut tasks: Vec<(u8, u64, Value)> = Vec::new();

    for session in &sessions {
        // The short id exists only for background sessions, the only kind that can be attached to.
        let short = session["id"].as_str().filter(|id| agents::valid_id(id));
        let Some(id) = session["sessionId"].as_str().or(short).filter(|id| agents::valid_id(id)) else { continue };
        let job = short.map(|s| read_json(&claude.join("jobs").join(s).join("state.json"))).unwrap_or(Value::Null);
        let state = state_of(session);
        // A long conversation goes on under a new id; the old one only looks finished.
        if state != "working" && continued_elsewhere(claude, id) {
            continue;
        }
        let transcript = history::transcript(claude, id);
        let left = transcript.as_deref().filter(|_| state != "working").and_then(history::left_at);
        if left.as_ref().is_some_and(|at| *at < recent) {
            continue;
        }
        let state = if left.is_some() { "closed" } else { state };
        let started = session["startedAt"].as_u64().unwrap_or(0);
        if state == "done" {
            let last = job["updatedAt"].as_str().map(String::from).unwrap_or_else(|| utc(started / 1000));
            if last < recent {
                continue;
            }
        }

        let cwd = session["cwd"].as_str().map(PathBuf::from);
        let holding = |folder: &Path| {
            let c = folder.canonicalize().ok()?;
            projects.iter().filter(|p| c.starts_with(&p.root)).max_by_key(|p| p.root.as_os_str().len())
        };
        // A chat started outside a project belongs to the one it has been working on.
        let (folder, project) = match cwd.as_deref().and_then(holding) {
            Some(project) => (cwd.clone(), Some(project)),
            None => match transcript.as_deref().and_then(|t| history::worked_in(t, named, aside)) {
                Some(i) => (Some(projects[i].root.clone()), Some(&projects[i])),
                None => (cwd.clone(), None),
            },
        };
        let title = text(&session["name"], 80)
            .or_else(|| cwd.as_ref()?.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "Claude session".into());
        let mut progress = plan_progress(claude, id).unwrap_or((0, 1));
        if state == "done" {
            progress = (progress.1, progress.1);
        }
        let mut task = json!({
            "id": id, "title": title, "state": state, "progress": [progress.0, progress.1],
            "who": if short.is_some() { "Agent" } else { "Claude" },
        });
        if let Some(short) = short {
            task["session"] = json!(short);
        }
        if let Some(transcript) = &transcript {
            task["about"] = history::about(transcript);
        }
        if let Some(note) = text(&session["waitingFor"], 80).filter(|_| state != "closed") {
            task["note"] = json!(format!("waiting for {note}"));
        }
        if let Some(needs) = text(&job["needs"], 300).filter(|_| state == "waiting") {
            task["needs"] = json!(needs);
        }
        if let Some(more) = text(&job["detail"], 300) {
            task["more"] = json!(more);
        }
        if let Some(cwd) = &cwd {
            // Where the chat was started: resuming it must happen there.
            task["cwd"] = json!(cwd.to_string_lossy());
        }
        if let Some(cwd) = &folder {
            let root = project.map(|p| p.root.clone());
            let files = files_in
                .entry((cwd.clone(), root))
                .or_insert_with_key(|(cwd, root)| changed_files(cwd, root.as_deref()));
            if !files.is_empty() {
                let verb = |new: bool| if new { "new" } else if state == "working" { "editing" } else { "changed" };
                task["files"] = files.iter().map(|(path, new)| json!([path, verb(*new)])).collect();
            }
            if let Some(project) = project {
                let mut parts: Vec<&str> = files.iter().filter_map(|(path, _)| part_of(&project.map, path)).collect();
                parts.sort_unstable();
                parts.dedup();
                let (building, pending) = if state == "working" { (parts, vec![]) } else { (vec![], parts) };
                task["project"] = json!(project.name);
                // Where a new agent for this work belongs, whatever folder the chat began in.
                task["folder"] = json!(project.root.to_string_lossy());
                task["building"] = json!(building);
                task["pending"] = json!(pending);
            }
        }
        let rank = match state {
            "waiting" => 0, // what needs you comes first
            "working" => 1,
            "idle" => 2,
            "stopped" => 3,
            _ => DONE,
        };
        tasks.push((rank, u64::MAX - started, task));
    }
    tasks.sort_by_key(|(rank, age, _)| (*rank, *age));
    let mut done = 0;
    tasks.retain(|(rank, _, _)| {
        done += usize::from(*rank == DONE);
        *rank != DONE || done <= MAX_DONE
    });
    Ok(tasks.into_iter().map(|(_, _, task)| task).collect())
}

fn transcript_of(claude: &Path, id: &str) -> Option<PathBuf> {
    std::fs::read_dir(claude.join("projects")).ok()?.flatten().map(|d| d.path().join(format!("{id}.jsonl"))).find(|p| p.is_file())
}

/// The end of a file, at most `bytes` of it.
fn tail_of(path: &Path, bytes: u64) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(bytes))).ok()?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).ok()?;
    Some(String::from_utf8_lossy(&tail).into_owned())
}

/// True when the transcript ends by saying the conversation carries on in another session.
fn continued_elsewhere(claude: &Path, id: &str) -> bool {
    transcript_of(claude, id).is_some_and(|t| history::cached("continued", &t, 0, || tail_of(&t, 64 * 1024).is_some_and(|tail| ends_continued(&tail))))
}

fn ends_continued(tail: &str) -> bool {
    tail.lines().rev().take(50).any(|line| {
        line.contains("continued-in") && serde_json::from_str::<Value>(line).is_ok_and(|v| v["type"] == "continued-in")
    })
}

/// [done, total] from the session's own to-do list, if it keeps one.
fn plan_progress(claude: &Path, id: &str) -> Option<(usize, usize)> {
    // Newer sessions keep one file per task.
    if let Ok(entries) = std::fs::read_dir(claude.join("tasks").join(id)) {
        let items: Vec<Value> = entries
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .map(|e| read_json(&e.path()))
            .collect();
        if let Some(progress) = count(&items) {
            return Some(progress);
        }
    }
    // Otherwise the last list written in the transcript; its end is enough.
    let transcript = transcript_of(claude, id)?;
    history::cached("plan", &transcript, 0, || tail_of(&transcript, 512 * 1024)?.lines().rev().find_map(plan_in_line))
}

fn plan_in_line(line: &str) -> Option<(usize, usize)> {
    if !line.contains("TodoWrite") && !line.contains("update_plan") {
        return None;
    }
    let entry: Value = serde_json::from_str(line).ok()?;
    entry["message"]["content"].as_array()?.iter().rev().find_map(|block| {
        let name = block["name"].as_str()?;
        let list = if name == "TodoWrite" {
            &block["input"]["todos"]
        } else if name.ends_with("__update_plan") {
            &block["input"]["items"]
        } else {
            return None;
        };
        count(list.as_array()?)
    })
}

fn count(items: &[Value]) -> Option<(usize, usize)> {
    let live: Vec<&str> = items.iter().filter_map(|i| i["status"].as_str()).filter(|s| *s != "deleted").collect();
    (!live.is_empty()).then(|| (live.iter().filter(|s| **s == "completed").count(), live.len()))
}

// ---------------------------------------------------------------- usage

/// What has been read of one transcript, so that each poll reads only what was added.
#[derive(Default)]
struct Seen {
    offset: u64,
    messages: HashMap<String, u64>,
}

#[derive(Default)]
struct Ledger {
    day: String,
    files: HashMap<PathBuf, Seen>,
}

static LEDGER: Mutex<Option<Ledger>> = Mutex::new(None);

/// Tokens used since local midnight, from the session files.
fn tokens_today(projects: &Path) -> Option<u64> {
    if !projects.is_dir() {
        return None;
    }
    let (midnight, day) = midnight()?;
    let mut guard = LEDGER.lock().unwrap_or_else(|e| e.into_inner());
    let ledger = guard.get_or_insert_with(Ledger::default);
    if ledger.day != day {
        *ledger = Ledger { day, ..Ledger::default() };
    }
    let since = UNIX_EPOCH + Duration::from_secs(midnight);
    for path in transcripts(projects, since, 4) {
        let read = ledger.files.entry(path.clone()).or_default();
        let _ = read_usage(&path, &ledger.day, read);
    }
    // A resumed session copies earlier messages into a new file: count each message once.
    let mut all: HashMap<&str, u64> = HashMap::new();
    for (id, tokens) in ledger.files.values().flat_map(|f| &f.messages) {
        let seen = all.entry(id).or_default();
        *seen = (*seen).max(*tokens);
    }
    Some(all.values().sum())
}

fn transcripts(dir: &Path, since: SystemTime, depth: u8) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() && depth > 0 {
            found.extend(transcripts(&path, since, depth - 1));
        } else if kind.is_file()
            && path.extension().is_some_and(|x| x == "jsonl")
            && entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= since)
        {
            found.push(path);
        }
    }
    found
}

fn read_usage(path: &Path, since: &str, read: &mut Seen) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    if length < read.offset {
        *read = Seen::default();
    }
    file.seek(SeekFrom::Start(read.offset))?;
    let mut reader = std::io::BufReader::new(file);
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line)?;
        // A line still being written is left for next time.
        if n == 0 || line.last() != Some(&b'\n') {
            return Ok(());
        }
        read.offset += n as u64;
        if let Some((id, tokens)) = std::str::from_utf8(&line).ok().and_then(|l| usage_in_line(l, since)) {
            let seen = read.messages.entry(id).or_default();
            *seen = (*seen).max(tokens);
        }
    }
}

/// (message id, tokens) for a reply made at or after `since` (UTC, as the files write it).
/// Cache reads are left out: they repeat the whole conversation at every step.
fn usage_in_line(line: &str, since: &str) -> Option<(String, u64)> {
    if !line.contains("\"usage\"") {
        return None;
    }
    let entry: Value = serde_json::from_str(line).ok()?;
    if entry["type"] != "assistant" || entry["timestamp"].as_str()? < since {
        return None;
    }
    let usage = entry["message"]["usage"].as_object()?;
    let tokens = ["input_tokens", "output_tokens", "cache_creation_input_tokens"]
        .iter()
        .filter_map(|k| usage.get(*k)?.as_u64())
        .sum();
    Some((entry["message"]["id"].as_str()?.to_string(), tokens))
}

/// Local midnight as seconds since 1970, and the same moment written in UTC.
fn midnight() -> Option<(u64, String)> {
    // SAFETY: both calls only write into the structure given to them.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return None;
        }
        (tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_isdst) = (0, 0, 0, -1);
        let start = u64::try_from(libc::mktime(&mut tm)).ok()?;
        Some((start, utc(start)))
    }
}

/// `YYYY-MM-DDTHH:MM:SS` in UTC.
pub fn utc(seconds: u64) -> String {
    let time = seconds as libc::time_t;
    // SAFETY: gmtime_r only writes into the structure given to it.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::gmtime_r(&time, &mut tm) };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

// ---------------------------------------------------------------- machine, services, notices

/// (total, available) in bytes.
fn meminfo(text: &str) -> Option<(u64, u64)> {
    let field = |name: &str| -> Option<u64> {
        let line = text.lines().find_map(|l| l.strip_prefix(name))?;
        line.split_whitespace().next()?.parse::<u64>().ok().map(|kb| kb * 1024)
    };
    let (total, available) = (field("MemTotal:")?, field("MemAvailable:")?);
    (total > 0 && available <= total).then_some((total, available))
}

/// (used, free for you) in bytes for the disk that holds `path`.
fn disk(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: the path is a C string, and statvfs only writes into the structure.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 || stat.f_blocks == 0 {
        return None;
    }
    let block = stat.f_frsize as u64;
    Some(((stat.f_blocks - stat.f_bfree) as u64 * block, stat.f_bavail as u64 * block))
}

/// A part of a whole, from 0 to 1, to two places.
fn share(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64 * 100.0).round() / 100.0
    }
}

fn size(bytes: u64) -> String {
    let gb = bytes as f64 / (1u64 << 30) as f64;
    if gb < 10.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{gb:.0} GB")
    }
}

fn service_name(service: &Service) -> String {
    if !service.name.is_empty() {
        return service.name.clone();
    }
    service.unit.clone().or_else(|| service.port.map(|p| format!("Port {p}"))).unwrap_or_else(|| "Service".into())
}

/// "running", "not running", "failed", or "not set up" when there is nothing to check.
fn service_state(service: &Service) -> &'static str {
    let unit = service.unit.as_ref().map(|unit| {
        let mut command = Command::new("systemctl");
        command.args(["--user", "is-active", "--", unit]);
        match run(command, Duration::from_secs(2)) {
            Ok(out) => match (out.stdout.trim(), out.code) {
                ("active" | "activating" | "reloading", _) => "running",
                ("failed", _) => "failed",
                // 4: there is no unit of that name.
                (_, Some(4)) => "not set up",
                ("", _) => "not set up",
                _ => "not running",
            },
            Err(_) => "not set up",
        }
    });
    let port = service.port.map(|port| {
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        match std::net::TcpStream::connect_timeout(&address, Duration::from_millis(150)) {
            Ok(_) => "running",
            Err(_) => "not running",
        }
    });
    // With both, the service is running only if both say so.
    match (unit, port) {
        (Some("running") | None, Some(port)) => port,
        (Some(unit), _) => unit,
        (None, None) => "not set up",
    }
}

/// A service as the screen shows it: its state, what it does, and for a unit when it ran and runs next.
fn describe(service: &Service, name: &str, state: &str) -> Value {
    let mut out = json!({ "name": name, "state": state, "about": service.about, "log": service.unit.is_some() });
    if let Some(unit) = &service.unit {
        for (key, value) in unit_times(unit) {
            out[key] = json!(value);
        }
    }
    out
}

/// The newest file matching a pattern with one `*` in its name, and its text.
fn newest_note(pattern: &str) -> Option<Value> {
    let path = config::expand(pattern);
    let dir = path.parent()?;
    let (before, after) = path.file_name()?.to_str()?.split_once('*')?;
    let newest = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(before) && n.ends_with(after) && n.len() >= before.len() + after.len()))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())?;
    let file = newest.path();
    let text = start_of(std::fs::File::open(&file).ok()?, 8192)?;
    let written = newest.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    Some(json!({ "file": file.to_string_lossy(), "written": written, "text": text.trim() }))
}

/// The first `limit` bytes as text. A character cut in two at the end is left out.
fn start_of(from: impl Read, limit: u64) -> Option<String> {
    let mut bytes = Vec::new();
    from.take(limit).read_to_end(&mut bytes).ok()?;
    if let Err(e) = std::str::from_utf8(&bytes) {
        if e.error_len().is_none() {
            bytes.truncate(e.valid_up_to());
        }
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The service a unit stands for: a timer reports on the service it starts.
fn served(unit: &str) -> String {
    unit.strip_suffix(".timer").map(|u| format!("{u}.service")).unwrap_or_else(|| unit.to_string())
}

fn unit_props(unit: &str, props: &[&str]) -> HashMap<String, String> {
    let mut command = Command::new("systemctl");
    command.args(["--user", "show"]).args(props.iter().map(|p| format!("--property={p}"))).args(["--", unit]);
    let Ok(out) = run(command, Duration::from_secs(2)) else { return HashMap::new() };
    out.stdout.lines().filter_map(|l| l.split_once('=')).filter(|(_, v)| !v.is_empty() && *v != "n/a" && *v != "0").map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

/// "Wed 2026-12-23 08:11:01 CET" becomes "Wed 23 Dec, 08:11".
fn when(systemd: &str) -> String {
    let parts: Vec<&str> = systemd.split_whitespace().collect();
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    match parts.as_slice() {
        [day, date, time, ..] => {
            let d: Vec<&str> = date.split('-').collect();
            let month = d.get(1).and_then(|m| m.parse::<usize>().ok()).and_then(|m| MONTHS.get(m.wrapping_sub(1)));
            match (d.get(2), month) {
                (Some(dd), Some(mm)) => format!("{day} {} {mm}, {}", dd.trim_start_matches('0'), time.get(..5).unwrap_or(time)),
                _ => systemd.to_string(),
            }
        }
        _ => systemd.to_string(),
    }
}

/// When the unit last ran, when it runs next, and how its last run ended.
fn unit_times(unit: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let service = served(unit);
    let s = unit_props(&service, &["Result", "ExecMainStartTimestamp", "ActiveEnterTimestamp"]);
    if unit.ends_with(".timer") {
        let t = unit_props(unit, &["LastTriggerUSec", "NextElapseUSecRealtime"]);
        if let Some(last) = t.get("LastTriggerUSec").or(s.get("ExecMainStartTimestamp")) {
            out.push(("last", when(last)));
        }
        if let Some(next) = t.get("NextElapseUSecRealtime") {
            out.push(("next", when(next)));
        }
    } else if let Some(since) = s.get("ActiveEnterTimestamp") {
        out.push(("since", when(since)));
    }
    if let Some(result) = s.get("Result") {
        out.push(("result", if result == "success" { "finished without errors".into() } else { format!("last run ended with: {result}") }));
    }
    out
}

/// The latest lines of a unit's log, without the date and host in front.
pub fn unit_log(unit: &str, lines: usize) -> Vec<String> {
    let mut command = Command::new("journalctl");
    command.args(["--user", "--no-pager", "-o", "short", "-n"]).arg(lines.to_string()).args(["-u", &served(unit)]);
    let Ok(out) = run(command, Duration::from_secs(3)) else { return Vec::new() };
    out.stdout
        .lines()
        .filter(|l| !l.starts_with("--"))
        .map(|l| {
            // "Dec 22 08:00:50 host proc[1]: text" keeps "Dec 22 08:00  text".
            let mut parts = l.splitn(5, ' ');
            let (m, d, t, _host, rest) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next(), parts.next().unwrap_or(""));
            let text = rest.split_once(": ").map_or(rest, |(_, x)| x);
            format!("{m} {d} {}  {text}", t.get(..5).unwrap_or(t))
        })
        .collect()
}

/// The approval service: up or not, what waits for a yes, and the latest decision. Local only.
fn guard_state(guard: &Guard) -> Value {
    use std::io::Write;
    let mut out = json!({ "name": guard.name, "about": guard.about, "state": "not running", "waiting": [], "last": null });
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], guard.port));
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(&address, Duration::from_millis(300)) else { return out };
    out["state"] = json!("running");
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let path = if guard.path.starts_with('/') { guard.path.as_str() } else { "/" };
    let asked = stream.write_all(format!("GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{}\r\n\r\n", guard.port).as_bytes());
    let requests = asked.map_err(|_| "it did not take the question".to_string()).and_then(|()| guard_answer(stream));
    let requests = match requests {
        Ok(requests) => requests,
        // Not knowing what waits is not the same as nothing waiting.
        Err(why) => {
            out["state"] = json!("error");
            out["error"] = json!(why);
            return out;
        }
    };
    let line = |r: &Value| json!({ "title": text_of(&r["title"]), "repo": text_of(&r["repo"]), "status": text_of(&r["status"]), "created": text_of(&r["created"]) });
    out["waiting"] = requests.iter().filter(|r| r["status"] == "waiting").map(line).collect();
    out["last"] = requests.iter().filter(|r| r["status"] != "waiting").max_by_key(|r| text_of(&r["created"])).map(line).unwrap_or(Value::Null);
    out["total"] = json!(requests.len());
    out
}

/// The list of requests in an HTTP answer, or what is wrong with it.
fn guard_answer(from: impl Read) -> Result<Vec<Value>, String> {
    const MOST: u64 = 1 << 20;
    let mut bytes = Vec::new();
    from.take(MOST + 1).read_to_end(&mut bytes).map_err(|_| "it did not finish answering".to_string())?;
    if bytes.len() as u64 > MOST {
        return Err("its answer is too long to read".into());
    }
    let text = String::from_utf8_lossy(&bytes);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("it gave no proper answer")?;
    let status = head.lines().next().unwrap_or("");
    if status.split_whitespace().nth(1) != Some("200") {
        return Err(format!("it answered: {}", status.chars().take(60).collect::<String>()));
    }
    serde_json::from_str(body).map_err(|_| "its answer is not a list of requests".into())
}

fn text_of(v: &Value) -> String {
    v.as_str().unwrap_or("").chars().take(120).collect()
}

fn failed_units() -> Vec<String> {
    let mut command = Command::new("systemctl");
    command.args(["--user", "list-units", "--state=failed", "--no-legend", "--plain"]);
    let Ok(out) = run(command, Duration::from_secs(2)) else { return Vec::new() };
    out.stdout.lines().filter_map(|l| l.split_whitespace().next()).map(String::from).collect()
}

fn notifications(services: &[(String, &str)], failed: &[String], disk: Option<(u64, u64)>) -> Vec<Value> {
    let notice = |level: &str, title: String, note: String| json!({ "level": level, "title": title, "note": note });
    let mut list: Vec<Value> = services
        .iter()
        .filter(|(_, state)| matches!(*state, "not running" | "failed"))
        .map(|(name, state)| notice("warn", format!("{name} is {state}"), "Listed in your settings as a service".into()))
        .collect();
    list.extend(failed.iter().take(5).map(|unit| notice("warn", format!("{unit} failed"), "A systemd user unit".into())));
    if let Some((used, free)) = disk {
        let left = share(free, used + free);
        if left < 0.10 {
            let level = if left < 0.03 { "alert" } else { "warn" };
            list.push(notice(level, "The disk is nearly full".into(), format!("{} free", size(free))));
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_files_parse() {
        let data = demo().expect("demo data");
        assert!(data["sample"]["tasks"].as_array().is_some_and(|t| !t.is_empty()));
        assert!(data["maps"]["demo-shop"]["part"].as_array().is_some_and(|p| !p.is_empty()));
    }

    #[test]
    fn globs() {
        for (glob, path) in [
            ("web/**", "web/a.js"),
            ("web/**", "web/deep/er/a.js"),
            ("**/*.sql", "schema.sql"),
            ("**/*.sql", "db/next/schema.sql"),
            ("api/*.py", "api/orders.py"),
            ("api/", "api/auth/login.py"),
            ("a/**/b/**/c", "a/x/b/y/z/c"),
            ("file?.txt", "file1.txt"),
            ("*ab*ab", "abxabab"),
        ] {
            assert!(glob_matches(glob, path), "{glob} should match {path}");
        }
        for (glob, path) in [("web/**", "website/a.js"), ("api/*.py", "api/auth/login.py"), ("*.md", "docs/a.md"), ("file?.txt", "file.txt")] {
            assert!(!glob_matches(glob, path), "{glob} should not match {path}");
        }
    }

    #[test]
    fn the_most_specific_glob_wins() {
        let map = read_map(
            "layers = ['Server']\n\
             [[part]]\nid = 'auth'\nname = 'Auth'\nkind = 'shield'\nlayer = 'Server'\nfiles = ['api/auth/**']\n\
             [[part]]\nid = 'api'\nname = 'API'\nkind = 'server'\nlayer = 'Server'\nfiles = ['api/**', 'api/auth/keys.py']\n",
        )
        .expect("a good map");
        assert_eq!(part_of(&map, "api/auth/login.py"), Some("auth"));
        assert_eq!(part_of(&map, "api/auth/keys.py"), Some("api"));
        assert_eq!(part_of(&map, "api/orders.py"), Some("api"));
        assert_eq!(part_of(&map, "README.md"), None);
        assert!(read_map("layers = ['A']").is_none());
        assert!(read_map("not toml [").is_none());
    }

    #[test]
    fn reads_git_status() {
        let files = porcelain(" M web/a.js\0?? new file.txt\0R  b.py\0a.py\0A  c.py\0");
        let expected = [("web/a.js", false), ("new file.txt", true), ("b.py", false), ("c.py", true)];
        assert_eq!(files, expected.map(|(p, n)| (p.to_string(), n)));
    }

    #[test]
    fn a_continued_conversation_is_not_finished() {
        let moved = r#"{"type":"user","message":{"role":"user","content":"hi"}}
{"type":"continued-in","sessionId":"a","continuedInSessionId":"b"}"#;
        assert!(ends_continued(moved));
        // Only the record itself counts, not a message that mentions it.
        assert!(!ends_continued(r#"{"type":"user","message":{"content":"what is continued-in?"}}"#));
    }

    #[test]
    fn session_states() {
        let state = |key: &str, value: &str| state_of(&json!({ key: value }));
        assert_eq!(state("status", "busy"), "working");
        assert_eq!(state("status", "idle"), "idle");
        assert_eq!(state("waitingFor", "permission prompt"), "waiting");
        assert_eq!(state("state", "blocked"), "waiting");
        assert_eq!(state("state", "done"), "done");
        assert_eq!(state("state", "failed"), "stopped");
        assert_eq!(state_of(&json!({ "state": "done", "status": "busy" })), "working");
    }

    #[test]
    fn a_failed_read_keeps_the_last_list() {
        let mut kept = None;
        let (tasks, trouble) = keep_last_good(&mut kept, Err("too slow".into()), 5);
        assert!(tasks.is_empty());
        assert_eq!(trouble, json!({ "message": "too slow", "as_of": null }));
        let (tasks, trouble) = keep_last_good(&mut kept, Ok(vec![json!({ "id": "a" })]), 10);
        assert_eq!((tasks.len(), trouble), (1, Value::Null));
        let (tasks, trouble) = keep_last_good(&mut kept, Err("too slow".into()), 20);
        assert_eq!(tasks[0]["id"], "a");
        assert_eq!(trouble["as_of"], 10);
        // A read that works and finds nothing does empty the list.
        assert!(keep_last_good(&mut kept, Ok(Vec::new()), 30).0.is_empty());
        assert!(keep_last_good(&mut kept, Err("x".into()), 40).0.is_empty());
    }

    #[test]
    fn a_long_note_is_cut_between_characters() {
        let text = "a".repeat(8191) + "é and more";
        assert_eq!(start_of(text.as_bytes(), 8192).unwrap(), "a".repeat(8191));
        assert_eq!(start_of("né".as_bytes(), 8192).unwrap(), "né");
    }

    #[test]
    fn a_bad_answer_from_the_guard_is_an_error() {
        let answer = |text: &str| guard_answer(text.as_bytes());
        assert_eq!(answer("HTTP/1.0 200 OK\r\n\r\n[{}]").unwrap().len(), 1);
        for bad in ["", "HTTP/1.0 500 No\r\n\r\n[]", "HTTP/1.0 200 OK\r\n\r\n<html>", "HTTP/1.0 200 OK\r\n\r\n{\"a\":1}"] {
            assert!(answer(bad).is_err(), "{bad:?}");
        }
        let long = format!("HTTP/1.0 200 OK\r\n\r\n[{}0]", "0,".repeat(600_000));
        assert!(answer(&long).unwrap_err().contains("too long"));
    }

    #[test]
    fn reads_to_do_lists() {
        let line = |name: &str, key: &str| {
            json!({ "message": { "content": [{ "type": "tool_use", "name": name, "input":
                { key: [{ "status": "completed" }, { "status": "in_progress" }, { "status": "pending" }] } }] } })
            .to_string()
        };
        assert_eq!(plan_in_line(&line("TodoWrite", "todos")), Some((1, 3)));
        assert_eq!(plan_in_line(&line("mcp__app__update_plan", "items")), Some((1, 3)));
        assert_eq!(plan_in_line(&line("Write", "todos")), None);
    }

    #[test]
    fn counts_each_reply_once() {
        let dir = std::env::temp_dir().join(format!("the-gate-usage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let reply = |id: &str, time: &str, output: u64| {
            json!({ "type": "assistant", "timestamp": time, "message": { "id": id, "usage":
                { "input_tokens": 1, "output_tokens": output, "cache_creation_input_tokens": 2, "cache_read_input_tokens": 999 } } })
            .to_string()
                + "\n"
        };
        let path = dir.join("a.jsonl");
        let mut text = reply("old", "2000-01-01T23:00:00.000Z", 50)
            + &reply("m1", "2000-01-02T01:00:00.000Z", 4)
            + &reply("m1", "2000-01-02T01:00:01.000Z", 10);
        std::fs::write(&path, format!("{text}{{\"half")).unwrap();
        let mut read = Seen::default();
        read_usage(&path, "2000-01-02T00:00:00", &mut read).unwrap();
        assert_eq!(read.messages.values().sum::<u64>(), 13);
        assert_eq!(read.offset, text.len() as u64);
        text += &reply("m2", "2000-01-02T02:00:00.000Z", 7);
        std::fs::write(&path, &text).unwrap();
        read_usage(&path, "2000-01-02T00:00:00", &mut read).unwrap();
        assert_eq!(read.messages.values().sum::<u64>(), 23);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn machine_and_notices() {
        assert_eq!(meminfo("MemTotal:  100 kB\nMemFree: 1 kB\nMemAvailable:  25 kB\n"), Some((102400, 25600)));
        assert_eq!(utc(86_400 + 3_661), "1970-01-02T01:01:01");
        let services = [("Shop".to_string(), "not running"), ("Docs".to_string(), "running")];
        let list = notifications(&services, &["sync.service".into()], Some((99, 1)));
        let titles: Vec<&str> = list.iter().filter_map(|n| n["title"].as_str()).collect();
        assert_eq!(titles, ["Shop is not running", "sync.service failed", "The disk is nearly full"]);
        assert_eq!(list[2]["level"], "alert");
        let nothing = Service { name: "x".into(), ..Service::default() };
        assert_eq!(service_state(&nothing), "not set up");
    }

    #[test]
    fn systemd_times_are_shortened() {
        assert_eq!(when("Wed 2026-12-23 08:11:01 CET"), "Wed 23 Dec, 08:11");
        assert_eq!(when("soon"), "soon");
        assert_eq!(served("backup.timer"), "backup.service");
        assert_eq!(served("model.service"), "model.service");
    }

    #[test]
    fn finds_project_folders() {
        let dir = std::env::temp_dir().join(format!("the-gate-projects-{}", std::process::id()));
        for sub in ["shop/.gate", ".hidden", "plain"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        std::fs::write(dir.join("shop/.gate/map.toml"), "layers = ['A']\npart = []\n").unwrap();
        let pattern = format!("{}/*", dir.display());
        assert_eq!(folders(Path::new(&pattern)).len(), 2);
        let found = projects(&[pattern], None);
        assert_eq!(found.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["shop"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
