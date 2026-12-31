//! The Gate: the command line, and the commands the window can call.

mod agents;
mod collect;
mod config;
mod history;
mod ideas;
mod layout;
mod mapgen;
mod notes;
mod server;
mod state;

use serde_json::{json, Value};

// Commands marked async run off the window's thread, so a slow read never freezes the screen.
#[tauri::command(async)]
fn snapshot() -> Result<Value, String> {
    collect::snapshot(&config::load()?)
}

#[tauri::command(async)]
fn voice(request: Value) -> Result<Value, String> {
    server::request(&request)
}

#[tauri::command(async)]
fn start_agent(prompt: String, cwd: Option<String>, name: Option<String>) -> Result<String, String> {
    let config = config::load()?;
    if config.mode != "live" {
        return Err("demo mode starts no real agents".into());
    }
    let cwd = cwd.map(|c| config::expand(&c)).unwrap_or_else(config::home);
    agents::start(&config, &prompt, &cwd, name.as_deref())
}

#[tauri::command(async)]
fn open_terminal(id: String) -> Result<(), String> {
    agents::open_terminal(&id)
}

#[tauri::command(async)]
fn hide_task(id: String, title: String, cwd: String, agent: Option<String>, waiting: bool) -> Result<(), String> {
    history::hide(&id, history::Hidden { title, cwd, agent, at: 0, waiting })
}

/// Shows a project folder in the file manager.
#[tauri::command(async)]
fn open_folder(path: String) -> Result<(), String> {
    let dir = config::expand(&path);
    if !dir.is_dir() {
        return Err("that folder is not there any more".into());
    }
    history::mark(&dir);
    std::process::Command::new("xdg-open")
        .arg(&dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("could not open the folder: {e}"))
}

/// A next task to offer for the project in `cwd`, from your notes folder. Nothing is started.
#[tauri::command(async)]
fn suggest_task(cwd: String) -> Option<serde_json::Value> {
    let folder = config::load().ok()?.notes;
    if folder.is_empty() {
        return None;
    }
    let (task, from) = notes::suggest(&config::expand(&folder), &config::expand(&cwd))?;
    Some(serde_json::json!({ "task": task, "from": from }))
}

/// The log of a service from the settings, by its name.
#[tauri::command(async)]
fn service_log(name: String) -> Result<Vec<String>, String> {
    let config = config::load()?;
    let service = config.services.iter().find(|s| s.name == name).ok_or("no service of that name")?;
    let unit = service.unit.as_ref().ok_or("this one has no log: it is checked by its port only")?;
    let lines = collect::unit_log(unit, 40);
    if lines.is_empty() { Err("the log is empty".into()) } else { Ok(lines) }
}

#[tauri::command(async)]
fn delete_recent(key: String) -> Result<(), String> {
    history::remove(&key)
}

// The two that take back a Hide or a Delete.
#[tauri::command(async)]
fn restore_recent(key: String) -> Result<(), String> {
    history::restore(&key)
}

#[tauri::command(async)]
fn unhide_task(id: String) -> Result<(), String> {
    history::unhide(&id)
}

#[tauri::command(async)]
fn load_layout() -> Option<layout::Layout> {
    layout::load()
}

#[tauri::command(async)]
fn save_layout(layout: layout::Layout) -> Result<(), String> {
    layout::save(layout)
}

#[tauri::command]
fn set_text_size(window: tauri::WebviewWindow, size: f64) -> Result<(), String> {
    window.set_zoom(size.clamp(1.0, 1.3)).map_err(|e| e.to_string())
}

/// Opens a chat in a terminal: a background agent is attached to, anything else is resumed. A chat
/// that is open somewhere else is resumed as a copy, so the two do not write over each other.
#[tauri::command(async)]
fn open_session(id: String, cwd: String, background: bool, open: bool) -> Result<(), String> {
    let cwd = config::expand(&cwd);
    history::mark(&cwd);
    history::unhide(&id)?;
    if background {
        agents::open_terminal(&id)
    } else {
        agents::resume(&id, &cwd, open)
    }
}

fn window() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![snapshot, voice, start_agent, open_terminal, open_session, hide_task, delete_recent, restore_recent, unhide_task, load_layout, save_layout, set_text_size, open_folder, service_log, suggest_task])
        .run(tauri::generate_context!())
        .expect("The Gate could not start");
}

const HELP: &str = "the-gate                open the window
the-gate serve          run the background server (voice and notices)
the-gate listen         start listening; again to stop
the-gate do \"...\"       act on a command
the-gate ask \"...\"      get an opinion, start nothing
the-gate say \"...\"      speak a sentence
the-gate stop           stop speaking or listening
the-gate silent [on|off]  no speaking or listening; alone it switches
the-gate status         what the server is doing
the-gate snapshot       print what the window would show";

fn run(args: &[String]) -> Result<(), String> {
    let text = args[1..].join(" ");
    let send = |request: Value| -> Result<(), String> {
        let answer = server::request(&request)?;
        if answer["ok"] == false {
            return Err(answer["error"].as_str().unwrap_or("the server refused").to_string());
        }
        match answer["answer"].as_str() {
            Some(a) => println!("{a}"),
            None => println!("{}", answer["state"].as_str().unwrap_or("ok")),
        }
        Ok(())
    };
    match args[0].as_str() {
        "serve" => server::serve(config::load()?),
        "listen" => send(json!({ "cmd": "listen" })),
        "stop" => send(json!({ "cmd": "stop" })),
        "silent" => {
            let answer = server::request(&json!({ "cmd": "silent", "text": text }))?;
            match answer["silent"].as_bool() {
                Some(on) => println!("silent mode {}", if on { "on" } else { "off" }),
                None => return Err(answer["error"].as_str().unwrap_or("the server refused").to_string()),
            }
            Ok(())
        }
        "status" => send(json!({ "cmd": "state" })),
        cmd @ ("do" | "ask" | "say") if !text.is_empty() => send(json!({ "cmd": cmd, "text": text })),
        "snapshot" => {
            // Printed once, so wait for the plan limits here.
            history::prime_limits();
            println!("{}", serde_json::to_string_pretty(&collect::snapshot(&config::load()?)?).map_err(|e| e.to_string())?);
            Ok(())
        }
        "version" | "--version" => {
            println!("the-gate {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        _ => Err(format!("unknown command\n\n{HELP}")),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        window();
    } else if let Err(e) = run(&args) {
        eprintln!("the-gate: {e}");
        std::process::exit(1);
    }
}
