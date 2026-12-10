//! Pinned items (folders *and* files): `~/.config/edots-fm/bookmarks.json`.
//! Each pin can have a custom name, icon (emoji / letter) and color.

use crate::{
    config::Settings,
    fsx::{self, Kind},
};
use serde_json::{json, Value};
use std::{fs, path::PathBuf};

#[derive(Clone)]
pub struct Bookmark {
    pub path: PathBuf,
    /// empty = use the file name
    pub name: String,
    /// empty = default painted icon
    pub glyph: String,
    pub color: Option<u32>,
    // runtime only
    pub kind: Kind,
    pub missing: bool,
}

impl Bookmark {
    pub fn new(path: PathBuf) -> Self {
        let mut b = Self { path, name: String::new(), glyph: String::new(), color: None, kind: Kind::Folder, missing: false };
        b.refresh();
        b
    }

    pub fn refresh(&mut self) {
        match fs::metadata(&self.path) {
            Ok(m) => {
                self.missing = false;
                self.kind = if m.is_dir() { Kind::Folder } else { fsx::kind_of(&self.ext()) };
            }
            Err(_) => {
                self.missing = true;
                let e = self.ext();
                self.kind = if e.is_empty() { Kind::Folder } else { fsx::kind_of(&e) };
            }
        }
    }

    pub fn ext(&self) -> String {
        self.path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default()
    }

    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.clone();
        }
        if self.path == fsx::home() {
            return "Home".into();
        }
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())
    }
}

fn file() -> PathBuf {
    Settings::dir().join("bookmarks.json")
}

pub fn load() -> Vec<Bookmark> {
    let Some(v) = fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        return vec![];
    };
    let Some(arr) = v.as_array() else { return vec![] };
    arr.iter()
        .filter_map(|o| {
            let path = PathBuf::from(o.get("path")?.as_str()?);
            let mut b = Bookmark::new(path);
            b.name = o.get("name").and_then(|x| x.as_str()).unwrap_or("").to_owned();
            b.glyph = o.get("icon").and_then(|x| x.as_str()).unwrap_or("").to_owned();
            b.color = o.get("color").and_then(|x| x.as_str()).and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok()).filter(|c| *c <= 0xffffff);
            Some(b)
        })
        .collect()
}

pub fn save(list: &[Bookmark]) {
    let v: Vec<Value> = list
        .iter()
        .map(|b| {
            json!({
                "path": b.path.to_string_lossy(),
                "name": b.name,
                "icon": b.glyph,
                "color": b.color.map(|c| format!("#{c:06x}")),
            })
        })
        .collect();
    let _ = fs::create_dir_all(Settings::dir());
    let tmp = Settings::dir().join("bookmarks.json.tmp");
    if fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap_or_default()).is_ok() {
        let _ = fs::rename(tmp, file());
    }
}
