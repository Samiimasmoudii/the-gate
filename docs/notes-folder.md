# The notes folder

One folder of plain text that you and your agents share. The default is `~/command-center`. Everything in it is
optional: a part of The Gate that finds nothing shows nothing. Keep it in a local git repository, so every change can
be undone. Do not push it: it is your private memory.

```
NOW.md                  what is going on, one line per project
decisions.md            what you decided, newest first
projects/NAME.md        what the next agent on this project must know
projects/NAME.log.md    a short log, see below
plan/GOAL.md            dates, progress and history of a goal, written by the dashboard
maps/NAME.toml          the 3D model of a project, see desktop/docs/MAP-FORMAT.md
ideas/                  things to do later
```

NAME is the name of the project's folder.

## The log

The first lines are a card. Every line after it is one event, so it stays quick to read and to write.

```
# shop
What: the web shop | State: live | Rules known: ask before touching payments | Open: see gaps

R | 2026-03-02 | fix | the basket forgets items after a reload
D1 | decision | Keep the basket in the database, not in the browser.
G1 | gap | Old baskets are never cleaned up; waits for you.
G1 | closed
```

`R` is something you asked, `D` a decision, `G` an open point. An open point that says "waits for you" shows up in the
dashboard under Now.

## Telling your agents

Put this in your `~/.claude/CLAUDE.md`:

```
Before you work on a project, read ~/command-center/NOW.md and ~/command-center/projects/NAME.md.
When I decide something that affects more than this task, add a line to ~/command-center/decisions.md.
When you finish, add what the next agent needs to that project's file. Never write keys or passwords there.
```
