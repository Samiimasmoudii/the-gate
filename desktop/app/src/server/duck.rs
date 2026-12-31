//! Turns other programs down while The Gate listens or speaks, and back up afterwards.
//!
//! Every playback stream except The Gate's own goes to `level` (never up, if it was already
//! quieter). Volumes are saved to a file first, so a crash cannot leave the machine quiet:
//! the next start puts them back.

use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the sound stays down after the last hold ends, so it does not bounce between
/// listening and answering, or between two sentences.
const LINGER: Duration = Duration::from_millis(1200);
/// How often new streams (a video that starts meanwhile) are looked for.
const LOOK: Duration = Duration::from_millis(500);
/// Quiet between turning the others down and the first word.
const GAP: Duration = Duration::from_secs(1);

#[derive(Default)]
struct State {
    holds: usize,
    released: Option<Instant>,
    running: bool,
    /// The first look for streams is done, so `lowered` can be trusted.
    looked: bool,
    /// When the first stream was turned down, in this stretch.
    lowered: Option<Instant>,
    /// Stream id → (volume before, volume we set).
    saved: HashMap<u32, (f32, f32)>,
}

#[derive(Clone)]
pub(crate) struct Duck {
    level: f32,
    file: PathBuf,
    state: Arc<Mutex<State>>,
}

/// Keeps the sound down while it lives.
pub(crate) struct Hold(Option<Duck>);

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(duck) = &self.0 {
            let mut s = duck.state.lock().unwrap_or_else(|e| e.into_inner());
            s.holds = s.holds.saturating_sub(1);
            if s.holds == 0 {
                s.released = Some(Instant::now());
            }
        }
    }
}

impl Duck {
    /// `None` when turned off (level 1 or more), in tests, or with no `wpctl`.
    pub(crate) fn new(level: f32, enabled: bool, file: PathBuf) -> Option<Duck> {
        if !enabled || !(0.0..1.0).contains(&level) || super::tools::find("wpctl").is_none() || super::tools::find("pw-dump").is_none() {
            return None;
        }
        let duck = Duck { level, file, state: Arc::default() };
        duck.restore_left_over();
        Some(duck)
    }

    pub(crate) fn hold(duck: &Option<Duck>) -> Hold {
        let Some(duck) = duck else { return Hold(None) };
        let start = {
            let mut s = duck.state.lock().unwrap_or_else(|e| e.into_inner());
            s.holds += 1;
            s.released = None;
            !std::mem::replace(&mut s.running, true)
        };
        if start {
            let worker = duck.clone();
            std::thread::spawn(move || worker.run());
        }
        Hold(Some(duck.clone()))
    }

    /// Waits until other sound has been down for a second, so speech never starts on top of it.
    /// Returns at once when nothing was playing.
    pub(crate) fn settle(duck: &Option<Duck>) {
        let Some(duck) = duck else { return };
        let give_up = Instant::now() + GAP * 2;
        while Instant::now() < give_up {
            let (looked, lowered) = {
                let s = duck.state.lock().unwrap_or_else(|e| e.into_inner());
                (s.looked, s.lowered)
            };
            match (looked, lowered) {
                (false, _) => std::thread::sleep(Duration::from_millis(20)),
                (true, None) => return,
                (true, Some(at)) => {
                    std::thread::sleep(GAP.saturating_sub(at.elapsed()));
                    return;
                }
            }
        }
    }

    fn run(&self) {
        loop {
            let done = {
                let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
                s.holds == 0 && s.released.is_some_and(|t| t.elapsed() >= LINGER)
            };
            if done {
                break;
            }
            self.lower_new();
            self.state.lock().unwrap_or_else(|e| e.into_inner()).looked = true;
            std::thread::sleep(LOOK);
        }
        let saved = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.running = false;
            s.looked = false;
            s.lowered = None;
            std::mem::take(&mut s.saved)
        };
        restore(&saved);
        let _ = std::fs::remove_file(&self.file);
    }

    fn lower_new(&self) {
        let ours = std::process::id();
        for id in other_streams(ours) {
            if self.state.lock().unwrap_or_else(|e| e.into_inner()).saved.contains_key(&id) {
                continue;
            }
            let Some(before) = volume(id) else { continue };
            let set = before.min(self.level);
            {
                let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
                s.saved.insert(id, (before, set));
                s.lowered.get_or_insert_with(Instant::now);
                // Written before the change, so a crash right after it can still be undone.
                let _ = std::fs::write(&self.file, serde_json::to_string(&s.saved).unwrap_or_default());
            }
            set_volume(id, set);
        }
    }

    fn restore_left_over(&self) {
        let Ok(text) = std::fs::read_to_string(&self.file) else { return };
        if let Ok(saved) = serde_json::from_str::<HashMap<u32, (f32, f32)>>(&text) {
            restore(&saved);
        }
        let _ = std::fs::remove_file(&self.file);
    }
}

/// Puts each stream back, unless it is gone or someone changed its volume meanwhile.
fn restore(saved: &HashMap<u32, (f32, f32)>) {
    for (&id, &(before, set)) in saved {
        if volume(id).is_some_and(|now| (now - set).abs() < 0.015) {
            set_volume(id, before);
        }
    }
}

fn quiet(program: &str) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    command
}

/// Playback streams that are not The Gate's own: its player marks its streams, and a stream
/// from this process or one of its children is skipped too.
fn other_streams(ours: u32) -> Vec<u32> {
    let Ok(out) = quiet("pw-dump").output() else { return Vec::new() };
    let Ok(Value::Array(objects)) = serde_json::from_slice::<Value>(&out.stdout) else { return Vec::new() };
    objects
        .iter()
        .filter_map(|o| {
            let props = &o["info"]["props"];
            if props["media.class"] != "Stream/Output/Audio" || props["the-gate.voice"] == true || props["the-gate.voice"] == "true" {
                return None;
            }
            let pid = props["application.process.id"].as_u64().or_else(|| props["application.process.id"].as_str()?.parse().ok());
            if pid.is_some_and(|p| p as u32 == ours || parent(p as u32) == Some(ours)) {
                return None;
            }
            o["id"].as_u64().map(|id| id as u32)
        })
        .collect()
}

fn parent(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name is in brackets and may hold spaces, so count from the last ')'.
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

fn volume(id: u32) -> Option<f32> {
    let out = quiet("wpctl").args(["get-volume", &id.to_string()]).output().ok()?;
    // "Volume: 0.42" or "Volume: 0.42 [MUTED]"
    String::from_utf8_lossy(&out.stdout).split_whitespace().nth(1)?.parse().ok()
}

fn set_volume(id: u32, level: f32) {
    let _ = quiet("wpctl").args(["set-volume", &id.to_string(), &format!("{level:.3}")]).stdout(Stdio::null()).status();
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_parent_from_proc() {
        let me = std::process::id();
        assert_eq!(super::parent(me), Some(std::os::unix::process::parent_id()));
    }

    #[test]
    fn turned_off_without_permission_or_with_level_one() {
        let file = std::env::temp_dir().join("the-gate-duck-test.json");
        assert!(super::Duck::new(0.05, false, file.clone()).is_none());
        assert!(super::Duck::new(1.0, true, file).is_none());
    }
}
