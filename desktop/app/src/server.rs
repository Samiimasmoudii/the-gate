//! The background server and the client that talks to it: the voice of The Gate.
//!
//! One thread per connection, so `state` and `stop` answer while a turn is thinking or speaking.
//! One thread speaks, so two sentences never overlap. `turn` and `hush` are counters: work started
//! under an older number knows it has been cancelled.

mod audio;
mod brain;
mod duck;
mod engine;
mod tools;
mod watch;

use crate::config::Config;
use crate::{agents, collect};
use brain::{Action, Exchange};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
pub(crate) use tools::Tools;

/// How many earlier exchanges the model is reminded of.
const HISTORY: usize = 6;
/// How long `stop` has to cancel an action when nothing can be spoken first.
const SILENT_GRACE: Duration = Duration::from_secs(3);
/// A snapshot younger than this is good enough to talk about.
const FRESH: Duration = Duration::from_secs(12);
/// The window asks every three seconds at most while it is on screen.
const WINDOW_GONE: Duration = Duration::from_secs(7);
/// A task nobody started is forgotten after this.
const PENDING_FOR: Duration = Duration::from_secs(600);

const RECORD: u8 = 0;
const FINISH: u8 = 1;
const DISCARD: u8 = 2;

#[derive(Default)]
struct Shared {
    heard: String,
    said: String,
    history: VecDeque<Exchange>,
    recording: Option<Arc<AtomicU8>>,
    thinking: u32,
    speaking: bool,
    snapshot: Option<(Instant, Value)>,
    /// When the window last asked how we are: it is open.
    window: Option<Instant>,
    /// An agent you asked for that waits for Start in the window.
    pending: Option<(u64, Instant, Action)>,
    offered: u64,
}

struct Utterance {
    text: String,
    hush: u64,
    done: mpsc::Sender<()>,
}

pub(crate) struct Hub {
    config: Config,
    tools: Tools,
    shared: Mutex<Shared>,
    /// Bumped to cancel thinking and any action not yet taken.
    turn: AtomicU64,
    /// Bumped to cancel speech.
    hush: AtomicU64,
    mouth: mpsc::Sender<Utterance>,
    engine: engine::Engine,
    duck: Option<duck::Duck>,
    /// Silent mode: no speaking and no listening, until it is turned off.
    silent: AtomicBool,
}

impl Hub {
    pub(crate) fn new(config: Config, tools: Tools) -> Arc<Hub> {
        let (mouth, queue) = mpsc::channel();
        let engine = engine::Engine::new(tools.engine.clone());
        let duck = duck::Duck::new(config.voice.duck, tools.duck, tools.socket.with_extension("ducked.json"));
        let silent = AtomicBool::new(tools.silent.exists());
        let hub = Arc::new(Hub {
            config,
            tools,
            shared: Mutex::default(),
            turn: AtomicU64::new(0),
            hush: AtomicU64::new(0),
            mouth,
            engine,
            duck,
            silent,
        });
        let speaker = hub.clone();
        std::thread::spawn(move || speaker.speak_from(queue));
        hub
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        // A panic in one connection must not silence the rest of the server.
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn state(&self) -> &'static str {
        let s = self.lock();
        if s.recording.is_some() {
            "listening"
        } else if s.thinking > 0 {
            "thinking"
        } else if s.speaking {
            "speaking"
        } else {
            "idle"
        }
    }

    fn handle(self: &Arc<Hub>, request: &Value) -> Value {
        let text = request["text"].as_str().unwrap_or("").trim();
        let result = match request["cmd"].as_str().unwrap_or("") {
            "state" => {
                let state = self.state();
                let voice = if !self.config.voice.enabled { Err("voice is turned off in the settings".to_string()) } else { self.engine.available() };
                let mut s = self.lock();
                if request["window"] == true {
                    s.window = Some(Instant::now());
                }
                let pending = s.pending.as_ref().filter(|p| p.1.elapsed() < PENDING_FOR).map(|(id, _, action)| {
                    let mut shown = action.to_json();
                    shown["id"] = json!(id);
                    shown
                });
                Ok(json!({ "state": state, "heard": s.heard, "said": s.said, "silent": self.silent.load(SeqCst),
                    "voice": voice.err().unwrap_or_default(), "pending": pending }))
            }
            // The window has started or cancelled what it was shown.
            "dismiss" => {
                let mut s = self.lock();
                if s.pending.as_ref().is_some_and(|p| Some(p.0) == request["id"].as_u64()) {
                    s.pending = None;
                }
                Ok(json!({}))
            }
            "silent" => self.set_silent(text).map(|on| json!({ "silent": on })),
            "listen" => self.listen().map(|state| json!({ "state": state })),
            "stop" => {
                self.stop();
                Ok(json!({}))
            }
            cmd @ ("do" | "ask") if !text.is_empty() => {
                let act = cmd == "do";
                // A new command replaces the one in hand; a question leaves it alone.
                let turn = if act { self.interrupt() } else { self.turn.load(SeqCst) };
                self.respond(text, act, turn).map(|(answer, action)| json!({ "answer": answer, "action": action }))
            }
            "say" if !text.is_empty() => self.can_speak().map(|()| {
                self.speak(text);
                json!({})
            }),
            "do" | "ask" | "say" => Err("there is no text".into()),
            _ => Err("unknown request".into()),
        };
        match result {
            Ok(mut answer) => {
                answer["ok"] = json!(true);
                answer
            }
            Err(error) => json!({ "ok": false, "error": error }),
        }
    }

    /// Cancels the turn in hand and whatever is being said. Returns the new turn number.
    fn interrupt(&self) -> u64 {
        self.hush.fetch_add(1, SeqCst);
        self.turn.fetch_add(1, SeqCst) + 1
    }

    fn stop(&self) {
        self.interrupt();
        self.lock().pending = None;
        if let Some(flag) = &self.lock().recording {
            flag.store(DISCARD, SeqCst);
        }
    }

    /// "on", "off", or nothing to switch. Turning it on cuts off speech and drops a recording.
    fn set_silent(&self, how: &str) -> Result<bool, String> {
        let on = match how {
            "on" => true,
            "off" => false,
            "" => !self.silent.load(SeqCst),
            _ => return Err("say on, off, or nothing to switch".into()),
        };
        let remembered = if on {
            self.tools.silent.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&self.tools.silent, ""))
        } else {
            std::fs::remove_file(&self.tools.silent).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        };
        if let Err(e) = remembered {
            eprintln!("the-gate: silent mode will not last a restart: {e}");
        }
        let was = self.silent.swap(on, SeqCst);
        if on {
            self.stop();
        }
        if was != on {
            let (title, body) = if on {
                ("Silent mode on", "No speaking and no listening. Answers show as text.")
            } else {
                ("Silent mode off", "The Gate can speak and listen again.")
            };
            self.tools.notify(title, body);
        }
        Ok(on)
    }

    fn can_speak(&self) -> Result<(), String> {
        if self.silent.load(SeqCst) {
            return Err("silent mode is on".into());
        }
        if !self.config.voice.enabled {
            return Err("voice is turned off in the configuration".into());
        }
        self.engine.available()
    }

    /// Queues a sentence. The receiver yields once it has been spoken or dropped.
    fn speak(&self, text: &str) -> mpsc::Receiver<()> {
        let (done, wait) = mpsc::channel();
        let _ = self.mouth.send(Utterance { text: text.to_string(), hush: self.hush.load(SeqCst), done });
        wait
    }

    fn speak_from(self: Arc<Hub>, queue: mpsc::Receiver<Utterance>) {
        for utterance in queue {
            // Never talk over the person who is talking.
            while self.lock().recording.is_some() && self.hush.load(SeqCst) == utterance.hush {
                std::thread::sleep(Duration::from_millis(50));
            }
            if self.hush.load(SeqCst) == utterance.hush && self.can_speak().is_ok() {
                {
                    let mut s = self.lock();
                    s.speaking = true;
                    s.said = utterance.text.clone();
                }
                let hold = duck::Duck::hold(&self.duck);
                if let Err(e) = self.voice_out(&utterance) {
                    eprintln!("the-gate: cannot speak: {e}");
                    self.tools.notify("The Gate", &utterance.text);
                }
                drop(hold);
                self.lock().speaking = false;
            }
            let _ = utterance.done.send(());
        }
    }

    /// Synthesises sentence by sentence, playing the first while the next is made.
    fn voice_out(self: &Arc<Hub>, utterance: &Utterance) -> Result<(), String> {
        let (ready, clips) = mpsc::sync_channel::<Result<std::path::PathBuf, String>>(1);
        let hub = self.clone();
        let hush = utterance.hush;
        let sentences = audio::sentences(&utterance.text);
        std::thread::spawn(move || {
            for sentence in sentences {
                if hub.hush.load(SeqCst) != hush {
                    break;
                }
                let started = Instant::now();
                let clip = hub.engine.speak(&sentence, &hub.config.voice.voice, hub.config.voice.speed).and_then(|(pcm, rate)| {
                    eprintln!(
                        "the-gate: made {} characters in {:.1} s, {:.1} s of speech",
                        sentence.len(),
                        started.elapsed().as_secs_f32(),
                        pcm.len() as f32 / rate.max(1) as f32
                    );
                    hub.tools.clip(&pcm, rate)
                });
                let failed = clip.is_err();
                if ready.send(clip).is_err() || failed {
                    break;
                }
            }
        });
        let mut first = true;
        let mut waiting = Instant::now();
        for clip in clips {
            let clip = clip?;
            eprintln!("the-gate: waited {:.1} s for the next piece", waiting.elapsed().as_secs_f32());
            if std::mem::take(&mut first) {
                duck::Duck::settle(&self.duck);
                if self.hush.load(SeqCst) != hush {
                    let _ = std::fs::remove_file(&clip);
                    break;
                }
            }
            let played = self.tools.play(&clip, || self.hush.load(SeqCst) != hush);
            let _ = std::fs::remove_file(&clip);
            played?;
            waiting = Instant::now();
            if self.hush.load(SeqCst) != hush {
                break;
            }
        }
        Ok(())
    }

    fn snapshot(&self) -> Result<Value, String> {
        if let Some((at, value)) = &self.lock().snapshot {
            if at.elapsed() < FRESH {
                return Ok(value.clone());
            }
        }
        let value = collect::snapshot(&self.config)?;
        self.lock().snapshot = Some((Instant::now(), value.clone()));
        Ok(value)
    }

    /// One exchange: think, answer aloud and, for a command, act once the answer has been said.
    fn respond(self: &Arc<Hub>, text: &str, act: bool, turn: u64) -> Result<(String, Option<Value>), String> {
        self.lock().heard = text.to_string();
        if act {
            // A new command replaces the one still waiting for Start.
            self.lock().pending = None;
        }
        if act && brain::is_cancel(text) {
            let answer = "Very well.".to_string();
            self.lock().said = answer.clone();
            self.speak(&answer);
            return Ok((answer, None));
        }

        self.lock().thinking += 1;
        let thought = self.think(text, act, turn);
        self.lock().thinking -= 1;
        let (mut reply, action) = thought?;
        if self.turn.load(SeqCst) != turn {
            return Err("cancelled".into());
        }
        // With the window on screen, you see the task and press Start. Without it, the spoken way stands.
        let shown = act && matches!(action, Some(Action::Start { .. })) && self.lock().window.is_some_and(|at| at.elapsed() < WINDOW_GONE);
        if shown {
            reply.push_str(" It's on screen: press Start, or Cancel.");
        }

        {
            let mut s = self.lock();
            s.said = reply.clone();
            s.history.push_back(Exchange { user: text.to_string(), reply: reply.clone() });
            while s.history.len() > HISTORY {
                s.history.pop_front();
            }
        }

        let described = action.as_ref().map(Action::to_json);
        let spoken = self.speak(&reply);
        if shown {
            if let Some(action) = action {
                self.tools.notify("Waiting for your Start", &action.summary());
                let mut s = self.lock();
                s.offered += 1;
                s.pending = Some((s.offered, Instant::now(), action));
            }
            return Ok((reply, described));
        }
        // Saving for later starts nothing, so a question may do it too.
        let allowed = act || matches!(action, Some(Action::Save { .. }));
        if let (Some(action), true) = (action, allowed && self.config.mode == "live") {
            let hub = self.clone();
            std::thread::spawn(move || {
                let started = Instant::now();
                let _ = spoken.recv();
                // Nothing was said aloud, so leave a moment to change one's mind.
                if hub.can_speak().is_err() {
                    std::thread::sleep(SILENT_GRACE.saturating_sub(started.elapsed()));
                }
                if hub.turn.load(SeqCst) != turn {
                    hub.tools.notify("Cancelled", &format!("Not done: {}", action.summary()));
                    return;
                }
                // The words heard may not be the words said, so what starts is also on screen.
                if !matches!(action, Action::Save { .. }) {
                    hub.tools.notify("Starting", &action.summary());
                }
                hub.perform(&action);
            });
        }
        Ok((reply, described))
    }

    fn think(&self, text: &str, act: bool, turn: u64) -> Result<(String, Option<Action>), String> {
        let snapshot = self.snapshot().unwrap_or_else(|e| json!({ "error": e }));
        let history: Vec<Exchange> = self.lock().history.iter().cloned().collect();
        brain::think(&self.config, &self.tools, &snapshot, &history, text, act, || self.turn.load(SeqCst) != turn)
    }

    fn perform(&self, action: &Action) {
        let result = match action {
            Action::Start { cwd, prompt, .. } => agents::start(&self.config, prompt, cwd, None).map(|_| ()),
            Action::Open { session } => agents::open_terminal(session),
            Action::Save { name, words } => crate::ideas::save(&crate::config::expand(&self.config.ideas), name, words).map(|_| ()),
        };
        match result {
            Ok(()) if matches!(action, Action::Save { .. }) => self.tools.notify("Saved for later", &action.summary()),
            Ok(()) => self.tools.notify("Done", &action.summary()),
            Err(e) => {
                self.tools.notify("That did not work", &e);
                self.speak(&format!("I am afraid that did not work. {e}"));
            }
        }
        // The picture has changed.
        self.lock().snapshot = None;
    }

    /// Starts listening, or finishes if it already is.
    fn listen(self: &Arc<Hub>) -> Result<&'static str, String> {
        if let Some(flag) = &self.lock().recording {
            let _ = flag.compare_exchange(RECORD, FINISH, SeqCst, SeqCst);
            return Ok("thinking");
        }
        self.can_speak()?;
        let turn = self.interrupt();
        let flag = Arc::new(AtomicU8::new(RECORD));
        {
            let mut s = self.lock();
            if s.recording.is_some() {
                return Ok("listening");
            }
            s.recording = Some(flag.clone());
            // A new turn: the last exchange must not show while the speaker talks.
            s.heard.clear();
            s.said.clear();
        }
        let hold = duck::Duck::hold(&self.duck);
        let recorder = match self.tools.record() {
            Ok(recorder) => recorder,
            Err(e) => {
                self.lock().recording = None;
                return Err(e);
            }
        };
        self.tools.earcon(true);
        let hub = self.clone();
        std::thread::spawn(move || hub.hear(recorder, flag, turn, hold));
        Ok("listening")
    }

    /// Records until silence or a second `listen`, then treats what was heard as a command.
    /// `_hold` keeps other sound down until the answer is under way.
    fn hear(self: Arc<Hub>, recorder: audio::Recorder, flag: Arc<AtomicU8>, turn: u64, _hold: duck::Hold) {
        let pcm = recorder.take(|| flag.load(SeqCst) != RECORD);
        // Count as thinking before listening ends, so the state never flickers to idle.
        {
            let mut s = self.lock();
            s.recording = None;
            s.thinking += 1;
        }
        let discard = flag.load(SeqCst) == DISCARD;
        self.tools.earcon(false);
        let heard = if discard { Ok(String::new()) } else { pcm.and_then(|pcm| self.transcribe(&pcm)) };
        self.lock().thinking -= 1;
        if discard || self.turn.load(SeqCst) != turn {
            return;
        }
        if let Ok(text) = &heard {
            eprintln!("the-gate: understood {} words", text.split_whitespace().count());
        }
        let failure = match heard {
            Ok(text) if text.is_empty() => Some("I did not catch that.".to_string()),
            Ok(text) => self.respond(&text, true, turn).err().filter(|e| e != "cancelled"),
            Err(e) => Some(e),
        };
        if let Some(failure) = failure {
            self.tools.notify("The Gate", &failure);
            self.lock().said = failure.clone();
            self.speak(&failure);
        }
    }

    fn transcribe(&self, pcm: &[i16]) -> Result<String, String> {
        let snapshot = self.lock().snapshot.as_ref().map(|(_, v)| v.clone());
        let names = brain::project_names(&self.config, snapshot.as_ref().unwrap_or(&Value::Null));
        self.engine.transcribe(pcm, &format!("{}, {}", self.config.core_name(), names.join(", ")))
    }

    fn serve_one(self: &Arc<Hub>, stream: UnixStream) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let mut line = String::new();
        if BufReader::new((&stream).take(64 * 1024)).read_line(&mut line).is_err() || line.is_empty() {
            return;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(request) => self.handle(&request),
            Err(_) => json!({ "ok": false, "error": "that is not JSON" }),
        };
        let _ = writeln!(&stream, "{answer}");
    }
}

/// Takes the socket, refusing if a server already holds it. The returned file is the lock.
fn claim(socket: &Path) -> Result<(UnixListener, std::fs::File), String> {
    let lock = std::fs::File::create(socket.with_extension("lock")).map_err(|e| format!("cannot create the lock file: {e}"))?;
    if lock.try_lock().is_err() || UnixStream::connect(socket).is_ok() {
        return Err("a server is already running".into());
    }
    // Whatever is left here belongs to a server that is gone.
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket).map_err(|e| format!("{}: {e}", socket.display()))?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    Ok((listener, lock))
}

/// Runs the server until it is stopped.
pub fn serve(config: Config) -> Result<(), String> {
    let tools = Tools::from_env()?;
    let (listener, _lock) = claim(&tools.socket)?;
    let hub = Hub::new(config, tools);
    match hub.can_speak() {
        Ok(()) => {
            // Load the models now, so the first reply is quick.
            let warm = hub.clone();
            std::thread::spawn(move || {
                if let Err(e) = warm.engine.warm() {
                    eprintln!("the-gate: {e}");
                }
            });
        }
        Err(e) => eprintln!("the-gate: running without speech: {e}"),
    }
    if hub.config.mode == "live" {
        let watcher = hub.clone();
        std::thread::spawn(move || watch::run(&watcher));
    }
    eprintln!("the-gate: listening on {}", hub.tools.socket.display());
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let hub = hub.clone();
                std::thread::spawn(move || hub.serve_one(stream));
            }
            Err(e) => eprintln!("the-gate: {e}"),
        }
    }
    Ok(())
}

/// Sends one request to a running server and returns its answer.
pub fn request(request: &Value) -> Result<Value, String> {
    let tools = Tools::from_env()?;
    let mut stream = UnixStream::connect(&tools.socket).map_err(|_| {
        let message = "the server is not running (start it with: the-gate serve)";
        // A keyboard shortcut has no terminal to complain to.
        if request["cmd"] == "listen" {
            tools.notify("The Gate", message);
        }
        message.to_string()
    })?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(150)));
    writeln!(stream, "{request}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).map_err(|e| format!("no answer from the server: {e}"))?;
    let answer: Value = serde_json::from_str(&line).map_err(|e| format!("the server's answer is not JSON: {e}"))?;
    if request["cmd"] == "listen" && answer["ok"] == false {
        tools.notify("The Gate", answer["error"].as_str().unwrap_or("could not listen"));
    }
    Ok(answer)
}

#[cfg(test)]
mod tests;
