//! A first map for a project that has none, drawn from its folders. No model is called. It is saved
//! with your notes and follows the folders from then on, until someone takes its first line away.

use std::path::Path;
use std::process::{Command, Stdio};

/// The first line of a drawn map. While it is there, the map is redrawn when the folders change.
pub const DRAWN: &str = "# Drawn by The Gate from the project's folders, and redrawn when they change. Delete this line to keep your edits.\n";
const PER_LAYER: usize = 5;
const LAYERS: [&str; 4] = ["Screens", "Code", "Data", "Checks"];
/// Folders that are built or downloaded, not part of what the project is.
const PASSED: [&str; 7] = ["node_modules", "target", "dist", "build-output", "__pycache__", "test-results", "vendor"];
const CODE_ENDS: [&str; 10] = [".py", ".js", ".ts", ".rs", ".sh", ".go", ".rb", ".java", ".c", ".cpp"];

struct Part {
    id: String,
    name: String,
    kind: &'static str,
    layer: usize,
    files: Vec<String>,
}

/// Where a folder belongs: (kind, layer).
fn place(folder: &str, web: bool) -> (&'static str, usize) {
    match folder.to_lowercase().as_str() {
        "web" | "ui" | "app" | "site" | "public" | "frontend" | "pages" | "client" => ("screen", 0),
        "src" if web => ("screen", 0),
        "test" | "tests" | "e2e" | "checks" | "bench" => ("shield", 3),
        "data" | "db" | "database" | "results" | "ledger" => ("db", 2),
        "docs" | "doc" | "notes" | "templates" | "prompts" | "assets" | "fonts" | "examples" | "demo" => ("store", 2),
        _ => ("server", 1),
    }
}

fn title(folder: &str) -> String {
    let words = folder.replace(['-', '_'], " ");
    let mut letters = words.chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// A short id, unique among the parts.
fn id_of(name: &str, taken: &[Part]) -> String {
    let plain: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let mut id = plain.clone();
    let mut n = 1;
    while taken.iter().any(|p| p.id == id) {
        n += 1;
        id = format!("{plain}-{n}");
    }
    id
}

fn quoted(text: &str) -> String {
    toml::Value::String(text.to_string()).to_string()
}

fn list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|i| quoted(i)).collect::<Vec<_>>().join(", "))
}

/// The map as text, in the format of `.gate/map.toml`.
pub fn draw(root: &Path) -> String {
    let web = root.join("package.json").is_file();
    let mut names: Vec<(String, bool)> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path().is_dir()))
        .filter(|(name, _)| !name.starts_with('.') && !PASSED.contains(&name.as_str()))
        .collect();
    names.sort();

    let mut parts: Vec<Part> = Vec::new();
    for (name, _) in names.iter().filter(|(_, dir)| *dir) {
        let (kind, layer) = place(name, web);
        // A full layer takes further folders into its last part.
        if parts.iter().filter(|p| p.layer == layer).count() == PER_LAYER {
            if let Some(last) = parts.iter_mut().rfind(|p| p.layer == layer) {
                last.name = "Other".into();
                last.files.push(format!("{name}/**"));
            }
            continue;
        }
        parts.push(Part { id: id_of(name, &parts), name: title(name), kind, layer, files: vec![format!("{name}/**")] });
    }
    let files: Vec<String> = names.iter().filter(|(_, dir)| !dir).map(|(name, _)| name.clone()).collect();
    let code: Vec<String> = files.iter().filter(|f| CODE_ENDS.iter().any(|end| f.ends_with(end))).cloned().collect();
    if !code.is_empty() && parts.iter().filter(|p| p.layer == 1).count() < PER_LAYER {
        parts.push(Part { id: id_of("main", &parts), name: "Main scripts".into(), kind: "server", layer: 1, files: code });
    }
    if parts.is_empty() {
        parts.push(Part { id: "files".into(), name: "Files".into(), kind: "store", layer: 2, files: if files.is_empty() { vec!["**".into()] } else { files } });
    }

    let used: Vec<usize> = (0..LAYERS.len()).filter(|l| parts.iter().any(|p| p.layer == *l)).collect();
    let first = |layer: usize| parts.iter().find(|p| p.layer == layer).map(|p| p.id.clone());
    let layers: Vec<String> = used.iter().map(|l| LAYERS[*l].to_string()).collect();
    let mut text = format!("{DRAWN}layers = {}\n", list(&layers));
    for part in &parts {
        // Screens use the code, and the code uses the data.
        let next = match part.layer {
            0 => first(1).or_else(|| first(2)),
            1 => first(2),
            _ => None,
        };
        let to: Vec<String> = next.filter(|_| Some(&part.id) == first(part.layer).as_ref()).into_iter().collect();
        text.push_str(&format!(
            "\n[[part]]\nid = {}\nname = {}\nkind = {}\nlayer = {}\nfiles = {}\n",
            quoted(&part.id), quoted(&part.name), quoted(part.kind), quoted(LAYERS[part.layer]), list(&part.files)
        ));
        if !to.is_empty() {
            text.push_str(&format!("talks_to = {}\n", list(&to)));
        }
    }
    text
}

/// Writes a new map. An existing file is left alone.
pub fn save(file: &Path, text: &str) {
    let Some(dir) = file.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let Ok(mut new) = std::fs::OpenOptions::new().write(true).create_new(true).open(file) else { return };
    if std::io::Write::write_all(&mut new, text.as_bytes()).is_ok() {
        commit(file, "Add");
    }
}

/// Writes a drawn map again after the folders changed.
pub fn redraw(file: &Path, text: &str) {
    if std::fs::write(file, text).is_ok() {
        commit(file, "Redraw");
    }
}

/// Commits the one file, if its folder is in git, whatever else is waiting there.
fn commit(file: &Path, verb: &str) {
    let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else { return };
    let git = |args: &[&str]| {
        Command::new("git").arg("-C").arg(dir).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    let name = name.to_string_lossy();
    if git(&["rev-parse", "--is-inside-work-tree"]) && git(&["add", "--", &name]) {
        git(&["commit", "-q", "-m", &format!("{verb} the map for {}", name.trim_end_matches(".toml")), "--", &name]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_become_parts_in_layers() {
        let dir = std::env::temp_dir().join(format!("gate-draw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["web", "lib", "data", "tests", "node_modules", ".git"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        std::fs::write(dir.join("run me.sh"), "").unwrap();
        let map: toml::Value = toml::from_str(&draw(&dir)).unwrap();
        let parts = map["part"].as_array().unwrap();
        let ids: Vec<&str> = parts.iter().filter_map(|p| p["id"].as_str()).collect();
        assert_eq!(ids, ["data", "lib", "tests", "web", "main"]);
        assert_eq!(map["layers"].as_array().unwrap().len(), 4);
        assert_eq!(parts[3]["talks_to"][0].as_str(), Some("lib"));
        assert_eq!(parts[4]["files"][0].as_str(), Some("run me.sh"));

        let file = dir.join("maps/x.toml");
        save(&file, "first");
        save(&file, "second");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "first");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_empty_folder_still_has_a_map() {
        let dir = std::env::temp_dir().join(format!("gate-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let map: toml::Value = toml::from_str(&draw(&dir)).unwrap();
        assert_eq!(map["part"].as_array().unwrap().len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
