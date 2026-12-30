//! Watches the agents and speaks up when one finishes, stops or needs the user. Each change is told once.

use super::Hub;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(10);
/// A session that flickers between states is not announced again within this time.
const AGAIN: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(crate) struct Watcher {
    states: HashMap<String, String>,
    told: HashMap<(String, String), Instant>,
    started: bool,
    /// The newest note file seen; the first look only remembers it.
    note: Option<Option<String>>,
    /// How many notices have been given, to vary their words and say "sir" now and then.
    told_count: usize,
    /// How you like to be addressed. Empty: not at all.
    pub address: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct News {
    pub title: String,
    pub spoken: String,
}

impl Watcher {
    /// Compares a snapshot with the last one. The first only sets the starting point.
    pub(crate) fn look(&mut self, snapshot: &Value, announce_done: bool, now: Instant) -> Vec<News> {
        let mut news = Vec::new();
        for task in snapshot["sample"]["tasks"].as_array().into_iter().flatten() {
            let (Some(id), Some(state)) = (task["id"].as_str(), task["state"].as_str()) else { continue };
            let before = self.states.insert(id.to_string(), state.to_string());
            // What is already stuck when watching begins is still news; the rest is only the starting point.
            if before.as_deref() == Some(state) || (!self.started && state != "waiting") {
                continue;
            }
            let title: String = task["title"].as_str().unwrap_or("An agent").chars().take(80).collect();
            let asks: Option<String> = task["needs"].as_str().map(|n| n.replace(['#', '*', '`'], "").chars().take(160).collect());
            let pick = |options: [String; 3]| options[self.told_count % 3].clone();
            let what = match state {
                "done" if announce_done => Some(("Finished", pick([
                    format!("{title} is done. Worth a look before anything else."),
                    format!("{title} has wrapped up. I'd review it first."),
                    format!("Good news: {title} has finished."),
                ]))),
                "stopped" => Some(("Stopped", pick([
                    format!("{title} stopped before finishing. I'd find out why before restarting it."),
                    format!("{title} has stopped early, I'm afraid."),
                    format!("{title} didn't make it to the end. Shall we look at why?"),
                ]))),
                "waiting" => Some(("Needs you", {
                    let spoken = pick([
                        format!("{title} needs your input."),
                        format!("{title} has a question for you."),
                        format!("{title} is waiting on you."),
                    ]);
                    match &asks {
                        Some(asks) => format!("{spoken} It asks: {asks}"),
                        None => spoken,
                    }
                })),
                "idle" if before.as_deref() == Some("working") => Some(("Ready", pick([
                    format!("{title} is ready for you."),
                    format!("{title} has finished its turn."),
                    format!("{title} is done for now and waiting."),
                ]))),
                _ => None,
            };
            let Some((kind, spoken)) = what else { continue };
            // A new question from the same agent is new.
            let key = (id.to_string(), format!("{state} {}", asks.as_deref().unwrap_or("")));
            if self.told.get(&key).is_some_and(|at| now.duration_since(*at) < AGAIN) {
                continue;
            }
            self.told.insert(key, now);
            news.push(News { title: format!("{kind}: {title}"), spoken: self.sir(spoken) });
        }
        // A new note, like the morning one, is read out once.
        let note = &snapshot["sample"]["note"];
        let file = note["note"]["file"].as_str().map(String::from);
        if let Some(seen) = &self.note {
            if file.is_some() && *seen != file {
                let name = note["name"].as_str().unwrap_or("note");
                let text: String = note["note"]["text"].as_str().unwrap_or("").replace(['#', '*', '`'], "").chars().take(600).collect();
                let spoken = self.sir(format!("Your {} is ready. {text}", name.to_lowercase()));
                news.push(News { title: format!("{name} is ready"), spoken });
            }
        }
        if note.is_object() {
            self.note = Some(file);
        }
        // A list that could not be read says nothing about where we start.
        self.started |= snapshot["sample"]["tasks_error"].is_null();
        news
    }
}

impl Watcher {
    /// Every third notice opens with your form of address, so it is said now and then, not every time.
    #[cfg(test)]
    pub(crate) fn sir_for_test(&mut self, spoken: &str) -> String {
        self.sir(spoken.to_string())
    }

    fn sir(&mut self, spoken: String) -> String {
        self.told_count += 1;
        let mut letters = self.address.trim().chars();
        let Some(first) = letters.next().filter(|_| self.told_count % 3 == 0) else { return spoken };
        let address: String = first.to_uppercase().chain(letters.take(29)).collect();
        // Names keep their capitals; only the plain openings are lowered.
        match ["Your ", "Good news"].iter().find(|w| spoken.starts_with(**w)) {
            Some(_) => format!("{address}, {}{}", spoken[..1].to_lowercase(), &spoken[1..]),
            None => format!("{address}, {spoken}"),
        }
    }
}

pub(crate) fn run(hub: &Arc<Hub>) {
    let mut watcher = Watcher { address: hub.config.voice.address.clone(), ..Watcher::default() };
    loop {
        if let Ok(snapshot) = hub.snapshot() {
            let news = watcher.look(&snapshot, hub.config.voice.announce_done, Instant::now());
            for item in &news {
                hub.tools.notify(&item.title, &item.spoken);
            }
            // Several at once become one short report.
            let spoken = match news.as_slice() {
                [] => None,
                [one] => Some(one.spoken.clone()),
                many => Some(format!(
                    "{} agents have news. {}",
                    many.len(),
                    many.iter().take(3).map(|n| n.title.replacen(':', ",", 1)).collect::<Vec<_>>().join(". ") + "."
                )),
            };
            if let Some(spoken) = spoken {
                if hub.config.voice.enabled {
                    hub.speak(&spoken);
                }
            }
        }
        std::thread::sleep(EVERY);
    }
}
