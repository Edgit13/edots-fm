//! Own settings: `~/.config/edots-fm/settings.json`.
//! Lets the app run fully standalone (no Edots dotfiles needed).

use crate::{fsx::SortKey, theme::Design};
use serde_json::{json, Value};
use std::{env, fs, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Follow the Edots shell if its config is found, otherwise standalone.
    Auto,
    Edots,
    Standalone,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dark,
    Light,
    System,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Home,
    Last,
    Custom,
}

#[derive(Clone, PartialEq)]
pub struct Settings {
    pub source: Source,
    pub design: Design,
    pub mode: Mode,
    pub accent: Option<u32>,
    pub corner: Option<u8>,
    pub ui_scale: f32,
    /// 0 = animations off
    pub anim: f32,
    pub ui_font: String,
    pub mono_font: String,
    pub view_grid: bool,
    pub sort: SortKey,
    pub sort_desc: bool,
    pub show_hidden: bool,
    pub thumbnails: bool,
    pub single_click: bool,
    pub start: Start,
    pub start_path: String,
    pub last_dir: String,
    pub show_places: bool,
    pub show_devices: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: Source::Auto,
            design: Design::Material,
            mode: Mode::Dark,
            accent: None,
            corner: None,
            ui_scale: 1.0,
            anim: 1.0,
            ui_font: String::new(),
            mono_font: String::new(),
            view_grid: false,
            sort: SortKey::Name,
            sort_desc: false,
            show_hidden: false,
            thumbnails: true,
            single_click: false,
            start: Start::Home,
            start_path: String::new(),
            last_dir: String::new(),
            show_places: true,
            show_devices: true,
        }
    }
}

fn s<'a>(v: &'a Value, a: &str, b: &str) -> Option<&'a str> {
    v.get(a)?.get(b)?.as_str()
}
fn f(v: &Value, a: &str, b: &str) -> Option<f64> {
    v.get(a)?.get(b)?.as_f64()
}
fn bl(v: &Value, a: &str, b: &str) -> Option<bool> {
    v.get(a)?.get(b)?.as_bool()
}

impl Settings {
    pub fn dir() -> PathBuf {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
            .join("edots-fm")
    }

    pub fn path() -> PathBuf {
        Self::dir().join("settings.json")
    }

    pub fn load() -> Self {
        let mut c = Self::default();
        let Some(v) = fs::read_to_string(Self::path()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
            return c;
        };
        match s(&v, "theme", "source") {
            Some("edots") => c.source = Source::Edots,
            Some("standalone") => c.source = Source::Standalone,
            _ => {}
        }
        if let Some(d) = s(&v, "theme", "design").and_then(Design::parse) {
            c.design = d;
        }
        match s(&v, "theme", "mode") {
            Some("light") => c.mode = Mode::Light,
            Some("system") => c.mode = Mode::System,
            _ => {}
        }
        c.accent = s(&v, "theme", "accent").and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok()).filter(|x| *x <= 0xffffff);
        c.corner = f(&v, "theme", "corner").map(|x| x.clamp(0.0, 32.0) as u8);
        if let Some(x) = f(&v, "theme", "ui_scale") {
            c.ui_scale = (x as f32).clamp(0.75, 2.0);
        }
        if let Some(x) = f(&v, "theme", "animation_speed") {
            c.anim = (x as f32).clamp(0.0, 4.0);
        }
        c.ui_font = s(&v, "theme", "ui_font").unwrap_or("").to_owned();
        c.mono_font = s(&v, "theme", "mono_font").unwrap_or("").to_owned();
        c.view_grid = s(&v, "view", "mode") == Some("grid");
        if let Some(k) = s(&v, "view", "sort") {
            c.sort = SortKey::from_key(k);
        }
        c.sort_desc = bl(&v, "view", "descending").unwrap_or(false);
        c.show_hidden = bl(&v, "view", "show_hidden").unwrap_or(false);
        c.thumbnails = bl(&v, "view", "thumbnails").unwrap_or(true);
        c.single_click = bl(&v, "view", "single_click").unwrap_or(false);
        match s(&v, "start", "mode") {
            Some("last") => c.start = Start::Last,
            Some("custom") => c.start = Start::Custom,
            _ => {}
        }
        c.start_path = s(&v, "start", "path").unwrap_or("").to_owned();
        c.last_dir = s(&v, "start", "last").unwrap_or("").to_owned();
        c.show_places = bl(&v, "sidebar", "show_places").unwrap_or(true);
        c.show_devices = bl(&v, "sidebar", "show_devices").unwrap_or(true);
        c
    }

    pub fn save(&self) {
        let v = json!({
            "theme": {
                "source": match self.source { Source::Auto => "auto", Source::Edots => "edots", Source::Standalone => "standalone" },
                "design": self.design.name(),
                "mode": match self.mode { Mode::Dark => "dark", Mode::Light => "light", Mode::System => "system" },
                "accent": self.accent.map(|a| format!("#{a:06x}")),
                "corner": self.corner,
                "ui_scale": self.ui_scale,
                "animation_speed": self.anim,
                "ui_font": self.ui_font,
                "mono_font": self.mono_font,
            },
            "view": {
                "mode": if self.view_grid { "grid" } else { "list" },
                "sort": self.sort.key(),
                "descending": self.sort_desc,
                "show_hidden": self.show_hidden,
                "thumbnails": self.thumbnails,
                "single_click": self.single_click,
            },
            "start": {
                "mode": match self.start { Start::Home => "home", Start::Last => "last", Start::Custom => "custom" },
                "path": self.start_path,
                "last": self.last_dir,
            },
            "sidebar": {
                "show_places": self.show_places,
                "show_devices": self.show_devices,
            },
        });
        let _ = fs::create_dir_all(Self::dir());
        let tmp = Self::dir().join("settings.json.tmp");
        if fs::write(&tmp, serde_json::to_string_pretty(&v).unwrap_or_default()).is_ok() {
            let _ = fs::rename(tmp, Self::path());
        }
    }
}
