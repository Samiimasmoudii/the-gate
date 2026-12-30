# The map file

One small file per project tells The Gate what the project is made of. It is `maps/NAME.toml` in your notes folder
(the `notes` setting), or else `.gate/map.toml` in the project. With a notes folder set, a project that has neither
gets a first map drawn from its folders and saved there. A drawn map follows the folders until you delete its first
line; any other map is never written over. **If the notes folder is a git repository, The Gate commits each map it
writes** ("Add the map for NAME", "Redraw the map for NAME"), that one file only.

The app reads the map and the uncommitted files that `git status` reports for the project, then lights the matching
parts. So every chat in one repository shows the same files. No model is called to draw it, so it opens instantly.

## Format

```toml
about = "What the project is, in one line"   # optional, shown above the model
layers = ["Screens", "Server", "Data"]   # front to back

[[part]]
id = "web"                    # short, unique in this file
name = "Web app"
kind = "screen"               # see Kinds
does = "What people use"      # optional, shown when the part is selected
layer = "Screens"
files = ["web/**"]            # globs, relative to the project root
talks_to = ["api"]            # ids of other parts; drawn as pipes

# Optional: a page preview for screen parts
look = { url = "http://127.0.0.1:3000", focus = "#checkout" }
```

## Kinds

| Kind | Drawn as | Use it for |
| --- | --- | --- |
| `screen` | A monitor | Web pages, apps, anything a person looks at |
| `server` | A box with status lights | Services, workers, scripts, timers |
| `db` | A cylinder | Databases |
| `store` | A small warehouse | Folders of files, notes, object storage |
| `vault` | A box with a dial | Keys and secrets |
| `shield` | A shield | Security checks, approvals, auth |
| `cloud` | A cloud | Anything outside the machine |

These stand as a symbol on a plinth: `docs`, `lab`, `mic`, `robot`, `clock`, `chip`, `game`, `brush`, `lens`,
`bell`, `calendar`, `chart`, `crate`. An unknown kind is drawn as a screen.

## States

| State | Look | When |
| --- | --- | --- |
| Idle | Blue | Nothing is happening there |
| Building | Orange, stacked boxes, one lifting out | An agent is changing its files now |
| Pending | Yellow, pulsing ring | Changed but waiting: stopped agent, unreviewed work, next step |

A file that matches no part still shows in the details list.
