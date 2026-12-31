# The Gate

A local desktop dashboard and voice assistant for the AI agents running on your own machine.

![The Gate](docs/media/overview.png)

A glowing core sits in the centre, with a name you can change. Glass panels around it show your current tasks, notifications, system status and
Claude usage. Press **Show inside** on a task to see its project as a small 3D scene you can orbit, with the parts
being worked on lit up. Or press a key and just say what you want.

## What you need

- Linux on x86_64 with a desktop session. **Tested only on Ubuntu 26.04.** The program is built in an Ubuntu 26.04
  container, so it is not expected to start on an older release without changing `build/Containerfile`. The script
  knows `apt`, `dnf` and `pacman`, but the last two have not been tried.
- podman, to compile it (and to run the speech engine).
- [Claude Code](https://claude.com/claude-code), signed in. The Gate reads what Claude Code keeps on your machine
  (`claude agents`, `~/.claude`, `/usage`); a new Claude Code version can change those.
- systemd user units, for the voice server and for the services you want to watch.
- PipeWire, to lower other sound while it listens or speaks.
- GNOME, only if you want the installer to bind the keyboard shortcuts.

## Install

From a copy of this repository, as your normal user:

```bash
./install.sh
```

It asks before installing any system package, compiles the program in a container (a few minutes the first time),
puts it in `~/.local/bin`, adds it to your apps, and builds the speech engine for voice mode (about 1 GB of
downloads, once).

| Option | Effect |
| --- | --- |
| `--no-voice` | The window only, no speech models |
| `--shortcut '<Super>space'` | Also bind "start listening" to a key (GNOME) |
| `--silent-shortcut '<Shift><Super>j'` | Also bind silent mode (no speaking, no listening) to a key (GNOME) |
| `--binary FILE` | Install a program you already built, instead of compiling |
| `--uninstall` | Remove it again, with your lists of hidden and deleted entries and your screen layout; your settings are kept |

## Demo or your machine

Settings live in `~/.config/the-gate/config.toml` (see [config.example.toml](config.example.toml)). The installer
writes it with `mode = "live"`, which reads your Claude sessions and recent projects, what is left of your plan limits, memory, disk and the services
you list. Set `mode = "demo"` to try it with invented data.

**Nothing starts on one click.** Starting work on a recent project, an agent on a task, or "Fix with Claude" on a
notification first shows the task, with Start and Cancel. A notification you sent an agent after then says Working,
Fixed, Needs you or Failed. For a task or a project it also shows what you last asked there and how it ended. The new agent is asked to pick up from the latest step,
and a finished chat it was started from moves to Recent projects. With `notes` set in the settings, a recent project's box
suggests the newest open gap from its log, or its `Next:` line.

**Show inside** draws a project as a 3D model from its [map](docs/MAP-FORMAT.md). Click a recent project to open it.

**The core** counts the agents, approvals and notifications that wait for you. It says "All clear" only when nothing
waits and what it shows is fresh; if your agents cannot be read it keeps the last list and says how old it is.

**Your map files.** With `notes` set, The Gate **writes map files into `NOTES/maps/`** for projects that have none,
redraws them when folders change, and **commits them** if that folder is a git repository. Delete a map's first line
to keep it as yours.

**Your layout**, which panels are shown and the text size are remembered in `~/.local/state/the-gate/`. Hide,
Delete, Dismiss and Reset can be undone for 8 seconds (Ctrl+Z).

**Hide** keeps a chat off the current tasks until you write in it again, or it asks you something new.
A chat you left with `/exit` shows as Closed. Closing its terminal window leaves a background agent running.

## Voice mode

Start the server (the installer can do this at login), then:

| Command | What happens |
| --- | --- |
| `the-gate listen` | Speak; it stops when you pause, and acts at once. Bind this to a key |
| `the-gate do "..."` | The same, typed |
| `the-gate ask "..."` | An opinion, and the action it would take; nothing is started |
| `the-gate stop` | Stop talking, and cancel what has not started yet |
| `the-gate silent [on\|off]` | Silent mode: no speaking and no listening, answers as text only. Alone it switches. It stays on after a restart |

With the window on screen, a command that would start an agent shows the task there and waits for Start. With the
window closed, it says what it will do and then does it; `the-gate stop` before then cancels.

It also speaks up when an agent finishes, stops or needs you. While it speaks or listens, other sound is lowered
(`duck` in the settings).

Speech to text (Whisper) and the voice (Kokoro, a calm British one) run on your machine, in a container with no
network. The thinking is done by Claude through your own account: your words and a short summary of the dashboard
are sent to it. English only for now.

## What agents may do

Claude only starts agents in folders you have trusted: run `claude` once in a new project and accept the prompt.
Agents work best from the root of a git repository, where they edit in their own worktree.

Agents started from The Gate may, without asking, edit inside the project folder, run `git status` and create a
branch. Other commands, tests included, ask first. They are told to ask before changing network settings, installing
or deleting. An agent with no project of its own (started in your home folder or in `agent.folder`) may not edit
anything without asking. The allowed tools are in your settings file. Read it before you
widen it: **a command you speak can be misheard.**

## Show inside

Give a project a short [map file](docs/MAP-FORMAT.md) at `.gate/map.toml`, listing its parts and which files belong
to each. No model is called to draw the scene.

## Keyboard

Shift+Space asks the core. Tab moves between the panels, the approvals bar, the core and the header (Shift+Tab
backwards), up and down move between items, right opens an item's actions, left goes back. On a panel's move button the
arrows move it, and Shift with the arrows resizes it.

## For developers

```bash
build/build.sh          # compile in a container
build/build.sh test     # run the tests
tests/clean-install.sh  # install in a fresh Ubuntu container and open the window
```

How it fits together: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). The screen is plain HTML and JavaScript with no
build step; the rest is Rust with Tauri.

## Known limits

- English only, with a British voice.
- The plan limits come from `claude -p /usage`, asked at most every five minutes. If that changes, only the token count shows.
- The page preview in Show inside is a sketch, not the real page.
- The demo values and answers in the window are invented.

## License

[MIT](../LICENSE). The title font, Michroma, is under the [SIL Open Font License](app/ui/fonts/OFL.txt).
