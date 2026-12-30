# The app

A Tauri program: the window, the live data and the voice server.

| Path | What it is |
| --- | --- |
| `src/` | The Rust side. See [../docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) |
| `ui/` | The screen, in plain HTML and JavaScript, with no build step and nothing loaded from the web |

## Build and run

The build happens in a container, so only podman is needed to build:

```bash
build/build.sh
```

```bash
app/target/release/the-gate
```

The first run of the script builds the image, which downloads Rust and the development packages. The program runs on
the host and needs the WebKitGTK 4.1 and GTK 3 libraries. The container uses Ubuntu 26.04; on another release, change
the base image in `build/Containerfile` to match.

Tests: `build/build.sh test`

The title font is Michroma, in `ui/fonts/` with its licence (SIL Open Font License).
