use super::audio::{sentences, Silence};
use super::brain::{interpret, is_cancel, Action};
use super::watch::Watcher;
use super::*;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("the-gate-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn script(dir: &Path, name: &str, body: &str) -> Vec<String> {
    let path = dir.join(name);
    std::fs::write(&path, body).expect("script");
    vec!["sh".into(), path.to_string_lossy().into_owned()]
}

/// A hub with no microphone, speakers, network or real Claude.
fn hub(dir: &Path, claude: &str) -> Arc<Hub> {
    let tools = Tools {
        socket: dir.join("gate.sock"),
        clips: dir.join("clips"),
        play: vec!["true".into()],
        record: vec!["cat".into(), dir.join("mic.raw").to_string_lossy().into_owned()],
        engine: script(dir, "engine", "echo '{}'\nwhile read -r line; do case \"$line\" in *'\"stt\"'*) echo '{\"ok\":true,\"text\":\"what next\"}';; *) echo '{\"ok\":true,\"audio\":\"AAAA\",\"rate\":24000}';; esac; done\n"),
        claude: script(dir, "claude", claude),
        notify: Vec::new(),
        duck: false,
        silent: dir.join("silent"),
    };
    Hub::new(Config::default(), tools)
}

const ANSWERS: &str = "cat >/dev/null\necho '{\"structured_output\":{\"say\":\"Starting that now.\",\"action\":\"start_agent\",\"project\":\"demo-shop\",\"prompt\":\"Fix it\"}}'\n";

fn wait_for(hub: &Arc<Hub>, what: impl Fn(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        let state = hub.handle(&json!({ "cmd": "state" }));
        if what(&state) {
            return state;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "stuck at {state}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn demo_converses_and_starts_nothing() {
    let hub = hub(&scratch("demo"), ANSWERS);
    let answer = hub.handle(&json!({ "cmd": "do", "text": "fix the button" }));
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["action"]["type"], "start_agent");
    assert!(answer["answer"].as_str().is_some_and(|a| a.contains("nothing is really started")));
    // An opinion names the action it proposes, and does not announce it as done.
    let asked = hub.handle(&json!({ "cmd": "ask", "text": "what do you think" }));
    assert_eq!(asked["action"]["prompt"], "Fix it");
    assert_eq!(asked["answer"], "Starting that now.");
}

#[test]
fn with_the_window_open_a_command_waits_for_start() {
    let hub = hub(&scratch("pending"), ANSWERS);
    assert_eq!(hub.handle(&json!({ "cmd": "state" }))["pending"], Value::Null);
    hub.handle(&json!({ "cmd": "state", "window": true }));
    let answer = hub.handle(&json!({ "cmd": "do", "text": "fix the button" }));
    assert!(answer["answer"].as_str().is_some_and(|a| a.ends_with("press Start, or Cancel.")), "{answer}");
    let pending = hub.handle(&json!({ "cmd": "state" }))["pending"].clone();
    assert_eq!((pending["type"].as_str(), pending["prompt"].as_str()), (Some("start_agent"), Some("Fix it")));
    hub.handle(&json!({ "cmd": "dismiss", "id": pending["id"] }));
    assert_eq!(hub.handle(&json!({ "cmd": "state" }))["pending"], Value::Null);
}

#[test]
fn state_and_stop_answer_while_thinking() {
    let hub = hub(&scratch("stop"), "exec sleep 30\n");
    let busy = hub.clone();
    let turn = std::thread::spawn(move || busy.handle(&json!({ "cmd": "do", "text": "think hard" })));
    wait_for(&hub, |s| s["state"] == "thinking");
    let start = Instant::now();
    assert_eq!(hub.handle(&json!({ "cmd": "stop" }))["ok"], true);
    assert_eq!(turn.join().expect("turn")["error"], "cancelled");
    assert!(start.elapsed() < Duration::from_secs(5));
    wait_for(&hub, |s| s["state"] == "idle");
}

#[test]
fn listening_hears_a_file_and_answers() {
    let dir = scratch("listen");
    // Half a second of quiet, a second of tone, two seconds of quiet.
    let tone = |i: usize| if i % 40 < 20 { 6000i16 } else { -6000 };
    let samples: Vec<i16> = (0..56_000).map(|i| if (8_000..24_000).contains(&i) { tone(i) } else { 0 }).collect();
    std::fs::write(dir.join("mic.raw"), samples.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>()).expect("audio");
    let hub = hub(&dir, ANSWERS);
    assert_eq!(hub.handle(&json!({ "cmd": "listen" }))["state"], "listening");
    let state = wait_for(&hub, |s| s["state"] == "idle" && s["said"] != "");
    assert_eq!(state["heard"], "what next");
}

#[test]
fn a_second_server_is_refused_and_a_stale_socket_is_replaced() {
    let dir = scratch("claim");
    let socket = dir.join("gate.sock");
    drop(UnixListener::bind(&socket).expect("stale socket"));
    let first = claim(&socket).expect("takes over a stale socket");
    assert_eq!(std::fs::metadata(&socket).expect("socket").permissions().mode() & 0o777, 0o600);
    assert!(claim(&socket).is_err());
    drop(first);
    // A program another test is just starting holds the dropped socket open for a moment.
    assert!((0..100).any(|_| claim(&socket).is_ok() || { std::thread::sleep(Duration::from_millis(10)); false }));
}

fn frames(silence: &mut Silence, level: i16, seconds: f32) -> Option<f32> {
    let frame: Vec<i16> = (0..480).map(|i| if i % 2 == 0 { level } else { -level }).collect();
    (0..(seconds / 0.03) as usize).find(|_| silence.done(&frame)).map(|i| i as f32 * 0.03)
}

#[test]
fn recording_ends_after_the_speaker_goes_quiet() {
    let mut s = Silence::default();
    assert_eq!(frames(&mut s, 50, 1.0), None);
    assert_eq!(frames(&mut s, 5000, 2.0), None);
    let after = frames(&mut s, 50, 5.0).expect("ends");
    assert!((2.4..2.6).contains(&after), "{after}");
    // Nobody speaks: give up. Endless noise: stop at the limit.
    assert!(frames(&mut Silence::default(), 50, 20.0).is_some_and(|t| t < 9.0));
    let mut loud = Silence::default();
    assert!(frames(&mut loud, 5000, 40.0).is_some_and(|t| t <= 30.0));
}

#[test]
fn audio_survives_the_trip() {
    for n in 0..8u8 {
        let bytes: Vec<u8> = (0..n).map(|i| i.wrapping_mul(97)).collect();
        assert_eq!(super::engine::decode(&super::engine::encode(&bytes)), Some(bytes));
    }
    assert_eq!(super::engine::encode(b"gate"), "Z2F0ZQ==");
}

#[test]
fn speech_is_cut_into_sentences() {
    assert_eq!(sentences("Yes. It is **done**. Shall I check it?"), ["Yes. It is done.", "Shall I check it?"]);
    assert_eq!(sentences("Understood, I am starting an agent now, and nothing else."), ["Understood, I am starting an agent now,", "and nothing else."]);
    // Each clip is made while the one before plays, so none is much longer than the one before.
    let long = "Done. The build finished without errors and all tests passed. The voice server was restarted. \
                Three agents are working, one on the tests, one on the website, and one on the dashboard. \
                The guard has one request open. It needs your PIN, and nothing else needs you today, \
                and the morning note will be ready at eight, with the weather and your calendar.";
    let pieces = sentences(long);
    assert!(pieces.len() >= 3, "{pieces:?}");
    for pair in pieces.windows(2) {
        assert!(pair[1].len() <= (pair[0].len() * 3).max(90), "{pieces:?}");
    }
    assert_eq!(pieces.join(" "), long.split_whitespace().collect::<Vec<_>>().join(" "));
}

#[test]
fn the_persona_uses_your_name_and_address() {
    let mut config = Config::default();
    let plain = super::brain::persona(&config);
    assert!(plain.contains("voice of The Gate") && !plain.contains("sir") && !plain.contains("{"));
    config.core_name = "  Home  Base ".into();
    config.voice.address = "captain".into();
    let named = super::brain::persona(&config);
    assert!(named.contains("voice of Home Base") && named.contains("as \"captain\""));
    config.core_name = String::new();
    assert_eq!(config.core_name(), "The Gate");
}

fn demo_snapshot() -> Value {
    crate::collect::demo().expect("demo")
}

#[test]
fn only_known_projects_and_sessions_are_acted_on() {
    let dir = scratch("projects");
    std::fs::create_dir_all(dir.join("shop")).expect("project");
    let config = Config { mode: "live".into(), projects: vec![format!("{}/*", dir.display())], ..Config::default() };
    let start = |project: &str| json!({ "say": "On it.", "action": "start_agent", "project": project, "prompt": "go" });
    let (_, action) = interpret(&config, &Value::Null, &start("Shop"), true, "").expect("ok");
    assert_eq!(action, Some(Action::Start { project: "shop".into(), cwd: dir.join("shop"), prompt: "go".into() }));
    for bad in ["../shop", "/etc", "", "other"] {
        let (say, action) = interpret(&config, &Value::Null, &start(bad), true, "").expect("ok");
        assert_eq!(action, None, "{bad}");
        assert!(say.contains("not started"));
    }
    let open = json!({ "say": "Opening.", "action": "open_terminal", "session": "0a1b2c3d" });
    assert_eq!(interpret(&config, &demo_snapshot(), &open, true, "").expect("ok").1, None);
    let listed = json!({ "sample": { "tasks": [{ "session": "0a1b2c3d" }] } });
    assert!(interpret(&config, &listed, &open, true, "").expect("ok").1.is_some());
    // Asked for an opinion, the same action is only offered; `respond` performs nothing then.
    assert!(interpret(&config, &listed, &open, false, "").expect("ok").1.is_some());
    assert_eq!(interpret(&config, &Value::Null, &start("other"), false, "").expect("ok"), ("On it.".to_string(), None));
}

#[test]
fn cancel_words() {
    assert!(is_cancel("Never mind."));
    assert!(!is_cancel("stop the backup service"));
}

#[test]
fn each_change_is_announced_once() {
    let snapshot = |state: &str| json!({ "sample": { "tasks": [{ "id": "a", "title": "Fix", "state": state, "session": "0a1b2c3d" }] } });
    let mut watcher = Watcher::default();
    let now = Instant::now();
    assert!(watcher.look(&snapshot("working"), true, now).is_empty());
    assert!(watcher.look(&snapshot("working"), true, now).is_empty());
    assert_eq!(watcher.look(&snapshot("done"), true, now).len(), 1);
    assert!(watcher.look(&snapshot("done"), true, now).is_empty());
    assert!(watcher.look(&snapshot("working"), true, now).is_empty());
    assert!(watcher.look(&snapshot("done"), true, now).is_empty(), "no chatter on flapping");
    assert!(watcher.look(&snapshot("working"), true, now).is_empty());
    assert_eq!(watcher.look(&snapshot("idle"), true, now)[0].title, "Ready: Fix");
    assert!(watcher.look(&snapshot("working"), false, now + AGAIN_TEST).is_empty());
    assert!(watcher.look(&snapshot("done"), false, now + AGAIN_TEST).is_empty(), "announce_done off");
}

const AGAIN_TEST: Duration = Duration::from_secs(600);

#[test]
fn a_blocked_agent_is_announced_once_with_its_question() {
    // No "note": `claude agents` often says blocked without saying what it waits for.
    let snapshot = |needs: Option<&str>| json!({ "sample": { "tasks": [{ "id": "a", "title": "Fix", "state": "waiting", "needs": needs }] } });
    let mut watcher = Watcher::default();
    let now = Instant::now();
    // Already blocked when watching starts.
    let news = watcher.look(&snapshot(Some("Allow `npm test`?")), true, now);
    assert_eq!(news.len(), 1);
    assert_eq!(news[0].title, "Needs you: Fix");
    assert_eq!(news[0].spoken, "Fix needs your input. It asks: Allow npm test?");
    assert!(watcher.look(&snapshot(Some("Allow `npm test`?")), true, now).is_empty());
    // One that says nothing about why is announced too.
    let mut watcher = Watcher::default();
    assert!(watcher.look(&json!({ "sample": { "tasks": [], "tasks_error": { "message": "x" } } }), true, now).is_empty());
    assert_eq!(watcher.look(&snapshot(None), true, now).len(), 1);
}

#[test]
fn a_new_note_is_read_out_once() {
    let snapshot = |file: &str| json!({ "sample": { "tasks": [], "note": { "name": "Morning note", "note": { "file": file, "text": "Today: **write** the README." } } } });
    let mut watcher = Watcher::default();
    let now = Instant::now();
    // The note already there when the server starts is not news.
    assert!(watcher.look(&snapshot("/n/22.md"), true, now).is_empty());
    assert!(watcher.look(&snapshot("/n/22.md"), true, now).is_empty());
    let news = watcher.look(&snapshot("/n/23.md"), true, now);
    assert_eq!(news.len(), 1);
    assert_eq!(news[0].spoken, "Your morning note is ready. Today: write the README.");
    assert!(watcher.look(&snapshot("/n/23.md"), true, now).is_empty());
}

#[test]
fn sir_now_and_then() {
    // No address, no "sir".
    let mut quiet = Watcher::default();
    assert!((0..6).all(|_| quiet.sir_for_test("Your note is ready.") == "Your note is ready."));
    let mut watcher = Watcher::default();
    watcher.address = "sir".into();
    let said: Vec<String> = (0..6).map(|_| watcher.sir_for_test("Your note is ready.")).collect();
    assert_eq!(said.iter().filter(|s| s.starts_with("Sir, your note")).count(), 2);
    assert_eq!(said[2], "Sir, your note is ready.");
    assert_eq!(said[0], "Your note is ready.");
}

#[test]
fn silent_mode_neither_speaks_nor_listens_and_lasts() {
    let dir = scratch("silent");
    let hub = hub(&dir, ANSWERS);
    assert_eq!(hub.handle(&json!({ "cmd": "say", "text": "hello" }))["ok"], true);
    assert_eq!(hub.handle(&json!({ "cmd": "silent" }))["silent"], true);
    assert_eq!(hub.handle(&json!({ "cmd": "state" }))["silent"], true);
    assert_eq!(hub.handle(&json!({ "cmd": "say", "text": "hello" }))["ok"], false);
    assert_eq!(hub.handle(&json!({ "cmd": "listen" }))["ok"], false);
    // Typed questions still get a written answer.
    assert_eq!(hub.handle(&json!({ "cmd": "ask", "text": "what do you think" }))["ok"], true);
    assert!(dir.join("silent").exists());
    let again = super::Hub::new(Config::default(), hub.tools.clone());
    assert_eq!(again.handle(&json!({ "cmd": "state" }))["silent"], true);
    assert_eq!(again.handle(&json!({ "cmd": "silent", "text": "off" }))["silent"], false);
    assert!(!dir.join("silent").exists());
    assert_eq!(again.handle(&json!({ "cmd": "say", "text": "hello" }))["ok"], true);
    assert_eq!(again.handle(&json!({ "cmd": "silent", "text": "loud" }))["ok"], false);
}
