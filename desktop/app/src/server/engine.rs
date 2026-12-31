//! The speech engine: one long-running process that reads and writes JSON lines. It is normally a
//! container without network, started once so the models stay loaded.

use super::tools::command;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;

const IMAGE: &str = "the-gate-speech";
/// Loading the models takes a few seconds; a slow machine may take many.
const PATIENCE: Duration = Duration::from_secs(90);

struct Running {
    child: Child,
    input: ChildStdin,
    lines: mpsc::Receiver<String>,
}

pub(crate) struct Engine {
    /// A replacement command; empty means the container.
    replacement: Vec<String>,
    running: Mutex<Option<Running>>,
    image_found: OnceLock<()>,
    /// When the image was last looked for and not there.
    missing: Mutex<Option<std::time::Instant>>,
}

fn container_name() -> String {
    format!("{IMAGE}-{}", std::process::id())
}

impl Engine {
    pub(crate) fn new(replacement: Vec<String>) -> Engine {
        Engine { replacement, running: Mutex::new(None), image_found: OnceLock::new(), missing: Mutex::new(None) }
    }

    pub(crate) fn available(&self) -> Result<(), String> {
        if !self.replacement.is_empty() || self.image_found.get().is_some() {
            return Ok(());
        }
        let mut missing = self.missing.lock().unwrap_or_else(|e| e.into_inner());
        let found = missing.is_none_or(|at| at.elapsed() > Duration::from_secs(30))
            && Command::new("podman").args(["image", "exists", IMAGE]).status().is_ok_and(|s| s.success());
        if !found {
            if missing.is_none_or(|at| at.elapsed() > Duration::from_secs(30)) {
                *missing = Some(std::time::Instant::now());
            }
            return Err("the speech engine is not built (run voice/build.sh)".into());
        }
        let _ = self.image_found.set(());
        Ok(())
    }

    fn start(&self) -> Result<Running, String> {
        let mut start = if self.replacement.is_empty() {
            let mut podman = Command::new("podman");
            // --log-driver=none: what goes through the pipe (speech, as text and sound) stays out of the journal.
            podman.args(["run", "--rm", "-i", "--log-driver=none", "--pull=never", "--network=none", "--cap-drop=all"]);
            podman.args(["--security-opt=no-new-privileges", "--read-only", "--tmpfs", "/tmp", "--name", &container_name(), IMAGE]);
            podman
        } else {
            command(&self.replacement)
        };
        let mut child = start
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start the speech engine: {e}"))?;
        let input = child.stdin.take().ok_or("no pipe to the speech engine")?;
        let output = child.stdout.take().ok_or("no pipe from the speech engine")?;
        let (send, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let running = Running { child, input, lines };
        match running.lines.recv_timeout(PATIENCE) {
            Ok(_ready) => Ok(running),
            Err(_) => {
                self.discard(running);
                Err("the speech engine did not start".into())
            }
        }
    }

    fn discard(&self, mut running: Running) {
        let _ = running.child.kill();
        let _ = running.child.wait();
        if self.replacement.is_empty() {
            // Killing the client can leave the container behind.
            let _ = Command::new("podman").args(["rm", "--force", "--ignore", &container_name()]).stdout(Stdio::null()).status();
        }
    }

    pub(crate) fn warm(&self) -> Result<(), String> {
        let mut slot = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            *slot = Some(self.start()?);
        }
        Ok(())
    }

    /// One request and its answer. A broken engine is dropped and started afresh next time.
    fn call(&self, request: Value) -> Result<Value, String> {
        let mut slot = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let mut running = match slot.take() {
            Some(mut running) => match running.child.try_wait() {
                Ok(None) => running,
                _ => self.start()?,
            },
            None => self.start()?,
        };
        let answer = writeln!(running.input, "{request}")
            .map_err(|_| "the speech engine stopped".to_string())
            .and_then(|()| running.lines.recv_timeout(PATIENCE).map_err(|_| "the speech engine did not answer".to_string()))
            .and_then(|line| serde_json::from_str::<Value>(&line).map_err(|_| "the speech engine answered nonsense".to_string()));
        match answer {
            Ok(answer) => {
                *slot = Some(running);
                if answer["ok"] == true {
                    Ok(answer)
                } else {
                    Err(format!("speech engine: {}", answer["error"].as_str().unwrap_or("failed")))
                }
            }
            Err(e) => {
                self.discard(running);
                Err(e)
            }
        }
    }

    pub(crate) fn transcribe(&self, pcm: &[i16], hints: &str) -> Result<String, String> {
        if pcm.is_empty() {
            return Ok(String::new());
        }
        let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let answer = self.call(json!({ "op": "stt", "audio": encode(&bytes), "hints": hints }))?;
        Ok(answer["text"].as_str().unwrap_or("").trim().to_string())
    }

    /// Returns samples and their rate.
    pub(crate) fn speak(&self, text: &str, voice: &str, speed: f32) -> Result<(Vec<i16>, u32), String> {
        let answer = self.call(json!({ "op": "tts", "text": text, "voice": voice, "speed": speed }))?;
        let bytes = decode(answer["audio"].as_str().unwrap_or("")).ok_or("the speech engine sent broken audio")?;
        let pcm = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        Ok((pcm, answer["rate"].as_u64().unwrap_or(24_000) as u32))
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut three = [0u8; 3];
        three[..chunk.len()].copy_from_slice(chunk);
        let n = u32::from_be_bytes([0, three[0], three[1], three[2]]);
        for i in 0..4 {
            out.push(if i <= chunk.len() { BASE64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

pub(crate) fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes().take_while(|&c| c != b'=') {
        bits = bits << 6 | BASE64.iter().position(|&b| b == c)? as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}
