//! Saving an idea or a task for later, the way the command center keeps them: a dated folder with
//! the words exactly as said, a log whose first line is the status, and a commit.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A short folder name from the model's suggestion: lower case, two to four plain words.
pub(crate) fn slug(name: &str) -> String {
    let words: Vec<String> = name
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(4)
        .map(String::from)
        .collect();
    if words.is_empty() { "note".into() } else { words.join("-") }
}

fn now(format: &str) -> String {
    Command::new("date")
        .arg(format!("+{format}"))
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// Saves `words` unchanged in `ideas/DATE-NAME/` and commits it if the folder is in git.
/// Returns the folder's name.
pub(crate) fn save(ideas: &Path, name: &str, words: &str) -> Result<String, String> {
    if !ideas.is_dir() {
        return Err(format!("the ideas folder {} is not there", ideas.display()));
    }
    let base = format!("{}-{}", now("%F"), slug(name));
    let (mut folder, mut n) = (base.clone(), 1);
    while ideas.join(&folder).exists() {
        n += 1;
        folder = format!("{base}-{n}");
    }
    let dir: PathBuf = ideas.join(&folder);
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("idea.md"), format!("{}\n", words.trim())).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("log.md"), format!("Status: Inbox\n\n- {} Saved by The Gate.\n", now("%F %H:%M"))).map_err(|e| e.to_string())?;
    let git = |args: &[&str]| {
        Command::new("git").arg("-C").arg(ideas).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    if git(&["rev-parse", "--is-inside-work-tree"]) {
        let path = format!("{folder}/");
        // Only this folder is committed, whatever else is waiting in the repository.
        if !(git(&["add", "--", &path]) && git(&["commit", "-q", "-m", &format!("Save idea: {folder}"), "--", &path])) {
            return Err(format!("saved in {folder}, but the commit failed"));
        }
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    #[test]
    fn saves_the_words_unchanged() {
        let dir = std::env::temp_dir().join(format!("the-gate-ideas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let words = "add a task to publish The Gate on GitHub once the bugs are fixed";
        let folder = super::save(&dir, "Publish The Gate!", words).expect("saved");
        assert!(folder.ends_with("-publish-the-gate"), "{folder}");
        assert_eq!(std::fs::read_to_string(dir.join(&folder).join("idea.md")).unwrap(), format!("{words}\n"));
        assert!(std::fs::read_to_string(dir.join(&folder).join("log.md")).unwrap().starts_with("Status: Inbox\n"));
        // The same name twice does not overwrite.
        assert_ne!(super::save(&dir, "Publish The Gate", "again").unwrap(), folder);
        assert_eq!(super::slug("../../etc"), "etc");
        assert_eq!(super::slug("  "), "note");
        assert!(super::save(&dir.join("missing"), "x", "y").is_err());
    }
}
