# The Gate

See what your coding agents are doing, answer them, and plan your work, from your desk or your phone.
It runs on your own Linux machine, on top of [Claude Code](https://claude.com/claude-code).

![The desktop window](docs/desktop.png)

| Part | What it is | Start here |
| --- | --- | --- |
| **Desktop window** | A window with every agent on this machine: which one waits for you and what it asks. Start work, look inside a project as a 3D model, or talk to it. | [desktop/](desktop/README.md) |
| **Dashboard** | A private web app for your phone and laptop: what waits for you, a plan with a calendar, your projects, your chats, reminders. | [dashboard/](dashboard/README.md) |

They work alone or together. Together they share one folder of plain text notes, described in
[docs/notes-folder.md](docs/notes-folder.md).

![The dashboard](docs/dashboard.png)

## Why

Running one agent is easy. With five, you lose track: one stopped an hour ago to ask a question, another finished
and nobody told you, and your plan lives somewhere else. The Gate puts what needs **you** first.

- **It tells the truth.** "All clear" means nothing waits and the data is fresh.
- **Nothing starts on one click.** You see the task before an agent gets it.
- **Plain files.** Notes, plan and decisions are text you can read, edit and keep in git.
- **It stays with you.** No account, no server of ours, no telemetry.

## What you need

- Linux with systemd. Tried on Ubuntu 26.04 only.
- [Claude Code](https://claude.com/claude-code), signed in. The agents use your own plan.
- For the desktop window: a desktop session, and podman to compile it. Voice needs PipeWire.
- For the dashboard: Python 3.11 or newer, git, and [Tailscale](https://tailscale.com) to reach it from your phone.

## Install

```bash
git clone <this repository's address> the-gate
cd the-gate
(cd desktop && ./install.sh)       # the window; --no-voice leaves the speech parts out
(cd dashboard && bash install.sh && bash dashboard.sh)  # the phone and laptop dashboard
```

No installer uses sudo without asking. Each part's README says what is written where, with the settings, and how to remove it.

## What leaves your machine

- What agents read and write goes to Claude through your own account, as in any Claude Code session.
- Voice: speech is turned into text on your machine. The text of a command goes to Claude.
- Notifications are encrypted, and carried by your browser's push service (Google, Mozilla or Apple).
- Calendars: the dashboard reads the addresses you add. It writes nothing back.

## Safety, honestly

An agent can do what your user can do. The window shows you the task before it starts an agent, and
passes on a short list of allowed tools. An agent started from the dashboard asks about each command, unless you change
`agent_permissions`. Neither uses the mode that skips all permission questions. That lowers the risk; it does not remove it. Use a separate user or machine
for work you would not hand to a new colleague. Never put the dashboard on the open internet: anyone who gets in can
start agents. Found a problem? See [SECURITY.md](SECURITY.md).

## State

Early, made by one person for daily use, then cleaned up for sharing. Things will change. Issues and ideas are
welcome; for a larger change, open an issue first.

[MIT](LICENSE). Not affiliated with Anthropic, Google or Tailscale.
