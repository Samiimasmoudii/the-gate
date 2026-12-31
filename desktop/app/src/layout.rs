//! Where you put the panels, which are shown and how large the text is. Kept in The Gate's state
//! folder, not in your settings file, and checked when read.

use crate::config;
use crate::state;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

const PANELS: [&str; 9] = ["tasks", "alerts", "status", "usage", "machine", "terminal", "recent", "sync", "note"];
/// The screen's grid.
const COLS: f64 = 24.0;
const ROWS: f64 = 16.0;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Layout {
    pub rects: HashMap<String, Rect>,
    /// None: the screen's own choice.
    pub shown: Option<Vec<String>>,
    /// The recent projects are collapsed.
    pub mini: Option<bool>,
    /// The size of everything, 1 being normal.
    pub text: Option<f64>,
}

/// Only what fits the screen is kept.
pub fn checked(mut layout: Layout) -> Layout {
    let slack = 0.001;
    layout.rects.retain(|name, r| {
        PANELS.contains(&name.as_str())
            && [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite())
            && r.x >= -slack && r.y >= -slack && r.w >= 1.0 && r.h >= 1.0
            && r.x + r.w <= COLS + slack && r.y + r.h <= ROWS + slack
    });
    if let Some(shown) = &mut layout.shown {
        let mut seen = Vec::new();
        shown.retain(|name| PANELS.contains(&name.as_str()) && !seen.contains(name) && { seen.push(name.clone()); true });
    }
    layout.text = layout.text.filter(|t| t.is_finite()).map(|t| t.clamp(1.0, 1.3));
    layout
}

fn file() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| config::home().join(".local/state")).join("the-gate/layout.json")
}

pub fn load() -> Option<Layout> {
    state::read::<Option<Layout>>(&file()).map(checked)
}

pub fn save(layout: Layout) -> Result<(), String> {
    state::update::<Option<Layout>>(&file(), |kept| *kept = Some(checked(layout)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_fits_is_kept() {
        let read: Layout = serde_json::from_str(
            r#"{"rects":{"tasks":{"x":0,"y":0,"w":8,"h":11},"note":{"x":20,"y":0,"w":8,"h":2},"usage":{"x":0,"y":0,"w":0,"h":2},"evil":{"x":0,"y":0,"w":1,"h":1}},
                "shown":["tasks","tasks","nothing"],"text":9}"#,
        )
        .unwrap();
        let kept = checked(read);
        assert_eq!(kept.rects.keys().collect::<Vec<_>>(), ["tasks"]);
        assert_eq!(kept.shown, Some(vec!["tasks".to_string()]));
        assert_eq!((kept.text, kept.mini), (Some(1.3), None));
    }
}
