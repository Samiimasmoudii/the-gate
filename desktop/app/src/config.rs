//! `~/.config/the-gate/config.toml`. Every field has a default, so the file is optional.
//! Without a file the app shows the demo.

use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub mode: String,
    pub projects: Vec<String>,
    #[serde(rename = "service")]
    pub services: Vec<Service>,
    pub voice: Voice,
    pub agent: Agent,
    /// An approval service on this machine to show at the bottom of the screen.
    pub guard: Option<Guard>,
    /// Where "save this idea" and "add a task for later" go, one folder each. Empty: nowhere.
    pub ideas: String,
    /// A folder of project notes to suggest the next task from (see `notes.rs`). Empty: none.
    pub notes: String,
    /// The name on the core, in the captions and in the spoken persona.
    pub core_name: String,
}

pub const CORE_NAME: &str = "The Gate";

impl Config {
    pub fn core_name(&self) -> String {
        let name: String = self.core_name.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !matches!(c, '"' | '<' | '>')).take(24).collect();
        if name.is_empty() { CORE_NAME.into() } else { name }
    }
}

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct Guard {
    pub name: String,
    /// Read from 127.0.0.1 only: a JSON list of requests, each with a title and a status.
    pub port: u16,
    pub path: String,
    pub about: String,
}

impl Default for Guard {
    fn default() -> Self {
        Guard { name: "Guard".into(), port: 0, path: "/requests.json".into(), about: String::new() }
    }
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Service {
    pub name: String,
    pub port: Option<u16>,
    pub unit: Option<String>,
    /// One sentence on what it does, shown and read aloud.
    pub about: Option<String>,
    /// Shown in a component of its own instead of in Status.
    pub panel: bool,
    /// Files it writes, like "~/notes/*-brief.md": the newest is shown in its own component and
    /// announced when a new one appears.
    pub note: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct Voice {
    pub enabled: bool,
    /// A Kokoro voice, or a blend such as "bm_george:0.6+bm_fable:0.4".
    pub voice: String,
    /// 1.0 is Kokoro's own pace; a little slower sounds less hurried.
    pub speed: f32,
    pub address: String,
    pub announce_done: bool,
    pub model: String,
    /// Other programs' volume while The Gate listens or speaks: 0.05 is 5%. 1 turns this off.
    pub duck: f32,
}

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct Agent {
    pub model: String,
    /// Where an agent with no project of its own is started.
    pub folder: String,
    pub permission_mode: String,
    pub allowed_tools: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: "demo".into(),
            projects: vec!["~/projects/*".into()],
            services: Vec::new(),
            voice: Voice::default(),
            agent: Agent::default(),
            guard: None,
            ideas: String::new(),
            notes: String::new(),
            core_name: CORE_NAME.into(),
        }
    }
}

impl Default for Voice {
    fn default() -> Self {
        Voice { enabled: true, voice: "bm_george".into(), speed: 0.95, address: String::new(), announce_done: true, model: "sonnet".into(), duck: 0.20 }
    }
}

impl Default for Agent {
    fn default() -> Self {
        // Edits only inside the folder the agent was started in. Reading there needs no rule.
        let tools = ["Edit(./**)", "Bash(git status:*)", "Bash(git switch -c:*)"];
        Agent { model: String::new(), folder: "~/projects".into(), permission_mode: "default".into(), allowed_tools: tools.map(String::from).to_vec() }
    }
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()))
}

/// Turns a leading `~/` into the home folder.
pub fn expand(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(path),
    }
}

/// The configuration, or an error naming what is wrong with the file.
pub fn load() -> Result<Config, String> {
    let path = std::env::var_os("THE_GATE_CONFIG").map(PathBuf::from).unwrap_or_else(|| home().join(".config/the-gate/config.toml"));
    match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}
