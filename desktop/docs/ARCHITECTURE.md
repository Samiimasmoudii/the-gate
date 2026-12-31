# How it fits together

One program, `the-gate`, with a few ways to run it:

| Command | What it does |
| --- | --- |
| `the-gate` | Opens the window |
| `the-gate serve` | The background server: voice mode, watching agents, speaking when work is done |
| `the-gate listen` | Start listening; run it again to stop. Meant for a keyboard shortcut |
| `the-gate do "..."` | Hand the server a typed command, as if it had been spoken |
| `the-gate say "..."` | Speak a sentence |
| `the-gate stop` | Stop speaking or listening |
| `the-gate status` | What the server is doing |
| `the-gate snapshot` | Print the data the window would show, as JSON |

## Modules

| File | Job |
| --- | --- |
| `app/src/main.rs` | Command line and the window's commands |
| `app/src/config.rs` | Reads `~/.config/the-gate/config.toml` |
| `app/src/collect.rs` | Reads the machine: Claude sessions and usage, memory, disk, services, the approvals list, project maps |
| `app/src/history.rs` | What chats say, what you hid and deleted, recent projects, plan limits |
| `app/src/mapgen.rs` | Draws a first map from a project's folders, and writes and commits it in your notes folder |
| `app/src/notes.rs` | Suggests a next task from your notes |
| `app/src/ideas.rs` | Saves "for later" ideas, one folder each, and commits them |
| `app/src/agents.rs` | Starts agents and opens their terminals |
| `app/src/state.rs` | The small state files: written whole, locked, an unreadable one kept aside |
| `app/src/layout.rs` | Where you put the panels, checked when read |
| `app/src/server.rs`, `app/src/server/` | The background server on a Unix socket |
| `voice/` | The speech engine (speech to text, text to speech) in a container without network |

## The socket

`$XDG_RUNTIME_DIR/the-gate.sock`, readable by you only. No network port. One request is one JSON line, one answer is
one JSON line.

| Request | Answer |
| --- | --- |
| `{"cmd":"state"}` | `{"ok":true,"state":"idle","heard":"","said":"","silent":false,"voice":"","pending":null}` (`state`: idle, listening, thinking, speaking; `voice`: why nothing can be spoken, or empty). With `"window":true` the server knows the window is open |
| `{"cmd":"listen"}` | Toggles listening. `{"ok":true,"state":"listening"}` |
| `{"cmd":"ask","text":"..."}` | `{"ok":true,"answer":"...","action":null}`: an opinion, with the action it proposes; nothing is started |
| `{"cmd":"do","text":"..."}` | Same answer shape, and acts at once |
| `{"cmd":"say","text":"..."}` | `{"ok":true}` |
| `{"cmd":"stop"}` | `{"ok":true}` |
| `{"cmd":"silent","text":"on"}` | `{"ok":true,"silent":true}`; `"off"`, or nothing to switch |
| `{"cmd":"dismiss","id":1}` | The window has started or cancelled the `pending` task with that id |

A failure is `{"ok":false,"error":"..."}`.

## Voice

Speech runs in the `the-gate-speech` container (build it with `voice/build.sh`), with no network and a read-only file
system. The server starts it once and keeps it, so the models stay loaded. It hears with faster-whisper (`small.en`,
English) and speaks with Kokoro. Audio stays in memory: clips to be played wait under `$XDG_RUNTIME_DIR` and are removed
after playing.

The thinking step is `claude -p` with no tools and safe mode on. It returns what to say and at most one action, which
the server accepts only for a known project folder or a listed session. For `do`, the reply is spoken first and the
action follows; `stop`, another command or `listen` before then cancels it. If the window asked for `state` in the last
few seconds, a command that would start an agent is not carried out: it is returned as `pending`, and the window shows
it with Start and Cancel. In demo mode nothing is started.

For testing without a microphone or speakers, these variables replace the outside programs: `THE_GATE_RECORD_CMD`
(prints raw 16 kHz mono 16-bit audio), `THE_GATE_PLAY_CMD` (gets a WAV file), `THE_GATE_ENGINE_CMD`,
`THE_GATE_CLAUDE`, `THE_GATE_NOTIFY_CMD`, and `THE_GATE_SOCKET` for the socket path.

## The data

`collect::snapshot` returns `{"mode":"demo"|"live","sample":{...},"maps":{...}}`. `sample` has the shape of
`demo/sample-data.json`; `maps` holds one parsed `.gate/map.toml` per project name.

Extra fields that live data may add: `tasks[].session` (a session id that can be opened), `tasks[].cwd`,
`tasks[].note`, `tasks[].more`, `usage.note`, `machine.memory_note`, `machine.disk_note`. `usage.five_hours` and
`usage.week` may be missing when they cannot be known; then `usage.tokens_today` holds a count. `tasks_error` is
`null`, or `{"message","as_of"}` when the sessions could not be read and `tasks` is the last good list. `guard.state`
is `running`, `not running` or `error` (with `guard.error`). Beside `sample`, `core_name` is the name on the core.

`the-gate snapshot` in live mode may write and commit map files in your notes folder, as the window does.

## Permissions for agents

Agents started by The Gate do safe steps alone (read, test, edit on a branch) and ask before changing network
settings, installing or deleting.
