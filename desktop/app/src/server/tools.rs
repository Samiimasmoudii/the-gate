//! The outside programs the server runs. Each can be replaced through an environment variable,
//! so tests can use files instead of the microphone and the speakers.

use crate::config;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Default)]
pub(crate) struct Tools {
    pub socket: PathBuf,
    /// Where clips wait to be played. It lives in memory, under the runtime folder.
    pub clips: PathBuf,
    /// Prints raw 16 kHz mono signed 16-bit audio. Empty: pw-record, else arecord.
    pub record: Vec<String>,
    /// Given a WAV file as its last argument. Empty: pw-play, else aplay.
    pub play: Vec<String>,
    /// Speaks the engine's protocol. Empty: the speech container.
    pub engine: Vec<String>,
    pub claude: Vec<String>,
    pub notify: Vec<String>,
    /// True only with the real speakers and microphone, so tests never touch the volume.
    pub duck: bool,
    /// Present while silent mode is on, so it lasts through a restart.
    pub silent: PathBuf,
}

fn words(name: &str) -> Vec<String> {
    std::env::var(name).unwrap_or_default().split_whitespace().map(String::from).collect()
}

pub(crate) fn command(words: &[String]) -> Command {
    let mut command = Command::new(&words[0]);
    command.args(&words[1..]);
    command
}

/// Looks a program up in PATH, then where a desktop session often forgets to look.
pub(crate) fn find(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain([config::home().join(".local/bin"), PathBuf::from("/usr/local/bin"), PathBuf::from("/usr/bin")])
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

fn first_of(choices: &[&[&str]]) -> Vec<String> {
    choices
        .iter()
        .find_map(|choice| {
            let program = find(choice[0])?;
            Some(std::iter::once(program.to_string_lossy().into_owned()).chain(choice[1..].iter().map(|s| s.to_string())).collect())
        })
        .unwrap_or_default()
}

impl Tools {
    pub(crate) fn from_env() -> Result<Tools, String> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        let socket = match std::env::var_os("THE_GATE_SOCKET") {
            Some(path) => PathBuf::from(path),
            None => runtime.as_ref().ok_or("XDG_RUNTIME_DIR is not set")?.join("the-gate.sock"),
        };
        let clips = socket.with_extension("clips");
        let mut tools = Tools {
            socket,
            clips,
            record: words("THE_GATE_RECORD_CMD"),
            play: words("THE_GATE_PLAY_CMD"),
            engine: words("THE_GATE_ENGINE_CMD"),
            claude: words("THE_GATE_CLAUDE"),
            notify: words("THE_GATE_NOTIFY_CMD"),
            duck: false,
            silent: std::env::var_os("XDG_STATE_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| config::home().join(".local/state"))
                .join("the-gate/silent"),
        };
        tools.duck = tools.play.is_empty() && tools.record.is_empty();
        if tools.record.is_empty() {
            tools.record = first_of(&[
                &["pw-record", "--raw", "--rate", "16000", "--channels", "1", "--format", "s16", "-"],
                &["arecord", "-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1"],
            ]);
        }
        if tools.play.is_empty() {
            tools.play = first_of(&[&["pw-play"], &["aplay", "-q"]]);
        }
        if tools.claude.is_empty() {
            tools.claude = first_of(&[&["claude"]]);
        }
        if tools.notify.is_empty() {
            tools.notify = first_of(&[&["notify-send", "--app-name=The Gate"]]);
        }
        Ok(tools)
    }

    /// A desktop notice. Failing to show one is not worth reporting.
    pub(crate) fn notify(&self, title: &str, body: &str) {
        if self.notify.is_empty() {
            return;
        }
        // "--" so that a title beginning with a dash is not read as an option.
        let child = command(&self.notify).arg("--").arg(title).arg(body).stdin(Stdio::null()).spawn();
        if let Ok(mut child) = child {
            std::thread::spawn(move || child.wait());
        }
    }
}
