//! Starts agents and opens their terminals.

use crate::config::{self, Config};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Added to the system prompt of every agent The Gate starts.
const RULES: &str = "Do safe steps on your own: read, test, and edit on a branch. \
Ask and wait for a yes before changing network settings, installing anything or deleting anything. \
End with one line that says Fixed, Needs you or Failed.";

const START_TIMEOUT: Duration = Duration::from_secs(30);

/// Starts a background Claude session in `cwd` and returns its id. `name` is what it is listed as;
/// without one Claude picks it.
pub fn start(config: &Config, prompt: &str, cwd: &Path, name: Option<&str>) -> Result<String, String> {
    // An agent with no project goes to the projects folder: Claude will not run one in the home folder.
    let fallback = crate::config::expand(&config.agent.folder);
    let cwd = if cwd == crate::config::home() && fallback.is_dir() { fallback.as_path() } else { cwd };
    let config = allowed_in(config, cwd, &crate::config::home(), &fallback);
    let mut args = start_args(&config, prompt)?;
    let name = name.map(str::trim).filter(|n| !n.is_empty()).map(|n| format!("--name={n}"));
    args.splice(1..1, name.clone());
    if !cwd.is_dir() {
        return Err(format!("{} is not a folder", cwd.display()));
    }
    let mut command = Command::new(claude());
    command.args(args).current_dir(cwd);
    // When The Gate is itself run from inside a Claude session, the new agent must not look like part of it.
    for name in ["CLAUDECODE", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_ENTRYPOINT"] {
        command.env_remove(name);
    }
    let out = run(command, START_TIMEOUT)?;
    if !out.ok {
        let why = if out.stderr.trim().is_empty() { &out.stdout } else { &out.stderr };
        // A folder you have not trusted yet: open it where you can say yes, with the task ready.
        if why.contains("not trusted") {
            let mut interactive = start_args(&config, prompt)?;
            interactive.retain(|a| a != "--bg");
            interactive.splice(0..0, name);
            terminal(cwd, &interactive)?;
            return Ok("opened in a terminal".into());
        }
        return Err(format!("Claude did not start: {}", plain(why).trim()));
    }
    parse_id(&out.stdout).ok_or_else(|| "Claude started but printed no session id".to_string())
}

/// An agent that has no project of its own (started in the home folder, in the folder for such
/// agents, or above either) may edit nothing without asking.
fn allowed_in(config: &Config, cwd: &Path, home: &Path, fallback: &Path) -> Config {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let (cwd, mut config) = (real(cwd), config.clone());
    if real(home).starts_with(&cwd) || real(fallback).starts_with(&cwd) {
        let edits = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
        config.agent.allowed_tools.retain(|t| !edits.iter().any(|e| t.starts_with(e)));
        // A mode that accepts edits by itself would undo that.
        if matches!(config.agent.permission_mode.trim(), "acceptEdits" | "auto") {
            config.agent.permission_mode = "default".into();
        }
    }
    config
}

/// Opens a terminal window attached to a session.
pub fn open_terminal(id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("that is not a session id".into());
    }
    terminal(&config::home(), &["attach".into(), id.into()])
}

/// Continues an earlier chat in a terminal. `copy` leaves the original untouched.
pub fn resume(id: &str, cwd: &Path, copy: bool) -> Result<(), String> {
    if !valid_id(id) {
        return Err("that is not a session id".into());
    }
    if !cwd.is_dir() {
        return Err(format!("{} is not a folder", cwd.display()));
    }
    let mut args = vec!["--resume".to_string(), id.to_string()];
    if copy {
        args.push("--fork-session".into());
    }
    terminal(cwd, &args)
}

/// Opens a terminal in `dir` running Claude with these arguments. No shell is involved.
fn terminal(dir: &Path, args: &[String]) -> Result<(), String> {
    let claude = claude();
    let dir_flag = |flag: &str| format!("{flag}{}", dir.display());
    // Each terminal wants the folder and the command introduced differently.
    let terminals: [(&str, Vec<String>); 4] = [
        ("ptyxis", vec!["--new-window".into(), dir_flag("--working-directory="), "--".into()]),
        ("gnome-terminal", vec![dir_flag("--working-directory="), "--".into()]),
        ("konsole", vec!["--workdir".into(), dir.display().to_string(), "-e".into()]),
        ("x-terminal-emulator", vec!["-e".into()]),
    ];
    for (name, before) in terminals {
        let Some(program) = find(name) else { continue };
        let mut command = Command::new(program);
        command.args(before).arg(&claude).args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        for name in ["CLAUDECODE", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_ENTRYPOINT"] {
            command.env_remove(name);
        }
        let mut child = command.spawn().map_err(|e| format!("could not open {name}: {e}"))?;
        std::thread::spawn(move || child.wait());
        return Ok(());
    }
    Err("no terminal found (looked for ptyxis, gnome-terminal, konsole, x-terminal-emulator)".into())
}

fn start_args(config: &Config, prompt: &str) -> Result<Vec<String>, String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("there is nothing to do".into());
    }
    let mode = match config.agent.permission_mode.trim() {
        "" | "default" => "manual",
        "bypassPermissions" => return Err("agents must be able to ask: bypassPermissions is not allowed".into()),
        other => other,
    };
    let mut args = vec!["--bg".to_string()];
    // --allowedTools takes a list, so another flag has to follow it.
    if !config.agent.allowed_tools.is_empty() {
        args.push("--allowedTools".into());
        args.extend(config.agent.allowed_tools.iter().filter(|t| !t.starts_with('-')).cloned());
    }
    args.extend(["--permission-mode".into(), mode.into()]);
    if !config.agent.model.is_empty() {
        args.extend(["--model".into(), config.agent.model.clone()]);
    }
    args.extend(["--append-system-prompt".into(), RULES.into()]);
    // After "--" a prompt that begins with a dash is still a prompt.
    args.extend(["--".into(), prompt.into()]);
    Ok(args)
}

/// Session ids are hexadecimal, short or in the long form with dashes.
pub fn valid_id(id: &str) -> bool {
    (6..=36).contains(&id.len()) && !id.starts_with('-') && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// Removes terminal colour codes.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The id in what `claude --bg` prints: the first word made of eight or more hex digits and dashes.
fn parse_id(output: &str) -> Option<String> {
    plain(output)
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find(|w| w.len() >= 8 && valid_id(w) && w.bytes().any(|b| b.is_ascii_digit()))
        .map(String::from)
}

/// Looks a program up in PATH, then in the folders a desktop session often leaves out.
fn find(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain([config::home().join(".local/bin"), PathBuf::from("/usr/local/bin"), PathBuf::from("/usr/bin")])
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// The Claude command.
pub fn claude() -> PathBuf {
    find("claude").unwrap_or_else(|| "claude".into())
}

pub struct Output {
    pub ok: bool,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Runs a command and gives up after `timeout`, so one stuck program never stalls the caller.
pub fn run(mut command: Command, timeout: Duration) -> Result<Output, String> {
    use std::io::Read;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", command.get_program().to_string_lossy()))?;
    // Read on the side, in pieces: something left running in the background may keep a pipe open.
    fn pipe(mut from: impl Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buffer = [0; 8192];
            while let Ok(n @ 1..) = from.read(&mut buffer) {
                if send.send(buffer[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        receive
    }
    let out = child.stdout.take().map(pipe);
    let err = child.stderr.take().map(pipe);
    let deadline = Instant::now() + timeout;
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let status = loop {
        // Keep draining while waiting.
        for (from, into) in [(&out, &mut stdout), (&err, &mut stderr)] {
            from.iter().flat_map(|r| r.try_iter()).for_each(|piece| into.extend(piece));
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{} took too long", command.get_program().to_string_lossy()));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let grace = Instant::now() + Duration::from_millis(300);
    for (from, into) in [(&out, &mut stdout), (&err, &mut stderr)] {
        if let Some(from) = from {
            while let Ok(piece) = from.recv_timeout(grace.saturating_duration_since(Instant::now())) {
                into.extend(piece);
            }
        }
    }
    Ok(Output {
        ok: status.success(),
        code: status.code(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_hex_ids_reach_a_terminal() {
        assert!(valid_id("0a1b2c3d"));
        assert!(valid_id("0a1b2c3d-1111-2222-3333-444455556666"));
        for bad in ["", "-abcdef12", "abc", "0a1b2c3d;id", "$(id)abcdef", "0a1b 2c3d", "my-session", "0a1b2c3d\n"] {
            assert!(!valid_id(bad), "{bad:?}");
        }
        assert!(open_terminal("x; rm -rf ~").is_err());
    }

    #[test]
    fn reads_the_printed_id() {
        assert_eq!(parse_id("Started \u{1b}[1m0a1b2c3d\u{1b}[0m\n  claude attach 0a1b2c3d\n").as_deref(), Some("0a1b2c3d"));
        assert_eq!(parse_id("backgrounded · 9f8e7d6c\n").as_deref(), Some("9f8e7d6c"));
        assert_eq!(parse_id("nothing here"), None);
    }

    #[test]
    fn start_arguments_keep_the_rules() {
        let mut config = Config::default();
        let args = start_args(&config, "  --help me ").unwrap();
        assert_eq!(args[0], "--bg");
        assert_eq!(&args[args.len() - 2..], ["--", "--help me"]);
        assert!(args.windows(2).any(|w| w == ["--permission-mode", "manual"]));
        assert!(args.iter().any(|a| a.contains("before changing network settings")));
        config.agent.permission_mode = "bypassPermissions".into();
        assert!(start_args(&config, "x").is_err());
        assert!(start_args(&Config::default(), " ").is_err());
    }

    #[test]
    fn an_agent_with_no_project_asks_before_editing() {
        let mut config = Config::default();
        config.agent.allowed_tools.push("Write(./**)".into());
        config.agent.permission_mode = "acceptEdits".into();
        let (home, fallback) = (Path::new("/nowhere/me"), Path::new("/nowhere/me/projects"));
        for cwd in ["/nowhere/me", "/nowhere/me/projects", "/nowhere/me/projects/", "/nowhere", "/"] {
            let narrowed = allowed_in(&config, Path::new(cwd), home, fallback);
            assert_eq!(narrowed.agent.allowed_tools, ["Bash(git status:*)", "Bash(git switch -c:*)"], "{cwd}");
            assert_eq!(narrowed.agent.permission_mode, "default", "{cwd}");
        }
        let kept = allowed_in(&config, Path::new("/nowhere/me/projects/shop"), home, fallback);
        assert_eq!(kept.agent.allowed_tools, config.agent.allowed_tools);
        assert_eq!(kept.agent.permission_mode, "acceptEdits");
    }

    #[test]
    fn a_stuck_program_is_stopped() {
        let mut sleep = Command::new("sleep");
        sleep.arg("5");
        assert!(run(sleep, Duration::from_millis(50)).is_err());
        let mut echo = Command::new("echo");
        echo.arg("hello");
        assert_eq!(run(echo, Duration::from_secs(5)).unwrap().stdout, "hello\n");
    }
}
