//! Suggests a next task for a project from plain notes kept outside it. You always confirm it.
//! The notes folder may hold `projects/NAME.log.md`, with lines like `G1 | gap | what is open` and
//! later `G1 | closed`, and `NOW.md`, with one line per project: `- **NAME**: ... Next: ...`.

use crate::config;
use std::path::Path;

/// The newest gap in a project's log that has not been closed.
fn open_gap(log: &str) -> Option<String> {
    let mut open: Vec<(&str, &str)> = Vec::new();
    for line in log.lines() {
        let mut fields = line.splitn(3, '|').map(str::trim);
        let (Some(id), Some(kind)) = (fields.next(), fields.next()) else { continue };
        if !id.strip_prefix('G').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        if kind == "closed" {
            open.retain(|(o, _)| *o != id);
        } else if kind == "gap" {
            if let Some(text) = fields.next().filter(|t| !t.is_empty()) {
                open.push((id, text));
            }
        }
    }
    open.last().map(|(_, text)| text.to_string())
}

fn plain_name(name: &str) -> String {
    name.trim().to_lowercase().replace(' ', "-")
}

/// What follows "Next:" on the project's line, up to the end of that sentence.
fn next_step(now: &str, name: &str) -> Option<String> {
    let wanted = plain_name(name);
    let line = now.lines().find(|l| {
        l.strip_prefix("- **").and_then(|r| r.split_once("**")).is_some_and(|(n, _)| plain_name(n) == wanted)
    })?;
    let rest = line.split_once("Next:")?.1;
    let end = [rest.find(". "), rest.find(" (")].into_iter().flatten().min().unwrap_or(rest.len());
    let step = rest[..end].trim().trim_end_matches('.');
    (!step.is_empty()).then(|| step.to_string())
}

/// The suggested task and where it came from, for the project that holds `cwd`.
pub fn suggest(notes: &Path, cwd: &Path) -> Option<(String, &'static str)> {
    let home = config::home();
    let now = std::fs::read_to_string(notes.join("NOW.md")).unwrap_or_default();
    // A chat may sit in a folder inside the project, so the folders above it are tried too.
    cwd.ancestors().take_while(|dir| *dir != home && dir.parent().is_some()).find_map(|dir| {
        let name = dir.file_name()?.to_str()?;
        let log = std::fs::read_to_string(notes.join("projects").join(format!("{name}.log.md"))).ok();
        log.as_deref()
            .and_then(open_gap)
            .map(|task| (task, "the project log"))
            .or_else(|| next_step(&now, name).map(|task| (task, "NOW.md")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_open_gap_wins() {
        let log = "# x\nR | 2026-01-01 | new | a thing\nG1 | gap | first\nG2 | gap | second\nG3 | gap | third\nG3 | closed\n";
        assert_eq!(open_gap(log).as_deref(), Some("second"));
        assert_eq!(open_gap("G1 | gap | only\nG1 | closed\n"), None);
    }

    #[test]
    fn next_step_is_read_from_the_project_line() {
        let now = "- **Other**: Next: no.\n- **The Demo**: built. Next: add the search box. See notes. (1 May)\n- **bare**: Next: ship it (2 May)\n";
        assert_eq!(next_step(now, "the-demo").as_deref(), Some("add the search box"));
        assert_eq!(next_step(now, "bare").as_deref(), Some("ship it"));
        assert_eq!(next_step(now, "missing"), None);
    }

    #[test]
    fn a_folder_inside_the_project_counts() {
        let dir = std::env::temp_dir().join(format!("gate-notes-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("projects")).unwrap();
        std::fs::write(dir.join("projects/shop.log.md"), "G1 | gap | fix the cart\n").unwrap();
        assert_eq!(suggest(&dir, Path::new("/work/shop/web")), Some(("fix the cart".into(), "the project log")));
        assert_eq!(suggest(&dir, Path::new("/work/unknown")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
