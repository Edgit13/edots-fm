//! Theme sync with the Edots shell.
//!
//! Reads (hot-reloaded, polled once per second by mtime):
//!   * design / mode / uiScale / animationSpeed from any settings JSON in
//!     `~/.config/quickshell/config` (or `~/.config/quickshell`)
//!   * `colors.json`        -> Material 3 palette
//!   * `colors-linear.json` -> Linear palette
//!   * Nothing uses its own fixed monochrome palette (like the shell does)
//! Palette changes are cross-faded, so wallpaper / design switches animate.

use crate::config::{Mode, Settings, Source};
use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke};
use serde_json::Value;
use std::{
    collections::{hash_map::DefaultHasher, HashMap},
    env, fs,
    hash::{Hash, Hasher},
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Design {
    Material,
    Nothing,
    Linear,
}

impl Design {
    pub fn name(self) -> &'static str {
        match self {
            Design::Material => "material",
            Design::Nothing => "nothing",
            Design::Linear => "linear",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "material" | "m3" | "material3" => Some(Self::Material),
            "nothing" => Some(Self::Nothing),
            "linear" => Some(Self::Linear),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub hi: Color32,
    pub top: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub outline: Color32,
    pub danger: Color32,
}

impl Palette {
    fn lerp(a: &Self, b: &Self, t: f32) -> Self {
        Self {
            bg: mix(a.bg, b.bg, t),
            surface: mix(a.surface, b.surface, t),
            hi: mix(a.hi, b.hi, t),
            top: mix(a.top, b.top, t),
            text: mix(a.text, b.text, t),
            dim: mix(a.dim, b.dim, t),
            accent: mix(a.accent, b.accent, t),
            on_accent: mix(a.on_accent, b.on_accent, t),
            outline: mix(a.outline, b.outline, t),
            danger: mix(a.danger, b.danger, t),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Shape {
    pub radius: u8,
    pub card: u8,
    pub row_h: f32,
}

pub fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Everything the UI needs to draw itself; cheap to copy.
#[derive(Clone, Copy)]
pub struct Look {
    pub design: Design,
    #[allow(dead_code)]
    pub dark: bool,
    pub p: Palette,
    pub s: Shape,
}

impl Look {
    /// Body text font. Nothing is fully monospaced (dot-matrix feel).
    pub fn font(&self, size: f32) -> FontId {
        if self.design == Design::Nothing {
            FontId::monospace(size * 0.93)
        } else {
            FontId::proportional(size)
        }
    }
    /// Small labels: mono in Nothing / Linear.
    pub fn label(&self, size: f32) -> FontId {
        if self.design == Design::Material {
            FontId::proportional(size)
        } else {
            FontId::monospace(size * 0.92)
        }
    }
    pub fn caps(&self, s: &str) -> String {
        if self.design == Design::Linear {
            s.to_uppercase()
        } else {
            s.to_owned()
        }
    }
    pub fn cr(&self) -> CornerRadius {
        CornerRadius::same(self.s.radius)
    }
    pub fn card(&self) -> CornerRadius {
        CornerRadius::same(self.s.card)
    }
}

fn shape_of(d: Design, corner: Option<u8>) -> Shape {
    let mut sh = base_shape(d);
    if let Some(r) = corner {
        sh.radius = r;
        sh.card = ((r as f32) * 1.5).round().min(48.0) as u8;
    }
    sh
}

fn base_shape(d: Design) -> Shape {
    match d {
        Design::Material => Shape { radius: 14, card: 22, row_h: 38.0 },
        Design::Nothing => Shape { radius: 10, card: 14, row_h: 36.0 },
        Design::Linear => Shape { radius: 2, card: 3, row_h: 30.0 },
    }
}

fn builtin(d: Design, dark: bool) -> Palette {
    let p = |bg, surface, hi, top, text, dim, accent, on_accent, outline, danger| Palette {
        bg: hex(bg),
        surface: hex(surface),
        hi: hex(hi),
        top: hex(top),
        text: hex(text),
        dim: hex(dim),
        accent: hex(accent),
        on_accent: hex(on_accent),
        outline: hex(outline),
        danger: hex(danger),
    };
    match (d, dark) {
        (Design::Material, true) => p(0x141218, 0x1d1b20, 0x2b2930, 0x36343b, 0xe6e0e9, 0xcac4d0, 0xd0bcff, 0x381e72, 0x49454f, 0xf2b8b5),
        (Design::Material, false) => p(0xfef7ff, 0xf3edf7, 0xece6f0, 0xe6e0e9, 0x1d1b20, 0x49454f, 0x6750a4, 0xffffff, 0xcac4d0, 0xb3261e),
        (Design::Nothing, true) => p(0x000000, 0x0b0b0b, 0x161616, 0x222222, 0xffffff, 0x8c8c8c, 0xd71921, 0xffffff, 0x2b2b2b, 0xd71921),
        (Design::Nothing, false) => p(0xf1f1f1, 0xffffff, 0xe8e8e8, 0xdcdcdc, 0x0a0a0a, 0x6b6b6b, 0xd71921, 0xffffff, 0xcfcfcf, 0xd71921),
        (Design::Linear, true) => p(0x07080a, 0x0c0e11, 0x12151a, 0x1a1e25, 0xe8eaed, 0x7d8590, 0x4faf87, 0x04120c, 0x232830, 0xe5534b),
        (Design::Linear, false) => p(0xf6f7f8, 0xffffff, 0xeceef0, 0xe1e4e8, 0x101214, 0x5d6670, 0x2f8f6b, 0xffffff, 0xd5d9de, 0xd13b33),
    }
}

// ---------------------------------------------------------------- file lookup

fn home() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn config_home() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config"))
}

fn settings_dirs() -> Vec<PathBuf> {
    let c = config_home();
    vec![c.join("quickshell/config"), c.join("quickshell"), c.join("edots")]
}

fn palette_dirs() -> Vec<PathBuf> {
    let mut d = settings_dirs();
    d.push(config_home().join("mango"));
    d
}

fn json_files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for d in dirs {
        let Ok(rd) = fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("json") {
                if e.metadata().map(|m| m.len() < 512 * 1024).unwrap_or(false) {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

fn signature() -> u64 {
    let mut h = DefaultHasher::new();
    for p in json_files(&palette_dirs()) {
        p.hash(&mut h);
        if let Ok(m) = fs::metadata(&p) {
            m.len().hash(&mut h);
            if let Ok(t) = m.modified() {
                t.hash(&mut h);
            }
        }
    }
    h.finish()
}

fn read_json(p: &PathBuf) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}

fn find_key<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => {
            if let Some(x) = m.get(key) {
                return Some(x);
            }
            m.values().find_map(|x| find_key(x, key))
        }
        Value::Array(a) => a.iter().find_map(|x| find_key(x, key)),
        _ => None,
    }
}

// ------------------------------------------------------------ palette parsing

fn parse_color(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    let ok = |c: char| c.is_ascii_hexdigit();
    if !s.chars().all(ok) {
        return None;
    }
    match s.len() {
        3 => {
            let v: Vec<u32> = s.chars().map(|c| c.to_digit(16).unwrap() * 17).collect();
            Some(Color32::from_rgb(v[0] as u8, v[1] as u8, v[2] as u8))
        }
        6 => u32::from_str_radix(s, 16).ok().map(hex),
        // Qt style #AARRGGBB
        8 => u32::from_str_radix(&s[2..], 16).ok().map(hex),
        _ => None,
    }
}

fn norm(k: &str) -> String {
    k.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

/// Descend through `colors` / `dark` / `light` wrappers to the flat scheme.
fn find_scheme(v: &Value, dark: bool) -> Option<&serde_json::Map<String, Value>> {
    let m = v.as_object()?;
    let mode = if dark { "dark" } else { "light" };
    for k in [mode, "colors", "scheme", "palette"] {
        if let Some(x) = m.get(k) {
            if x.is_object() {
                return find_scheme(x, dark);
            }
        }
    }
    Some(m)
}

fn flatten(m: &serde_json::Map<String, Value>) -> HashMap<String, Color32> {
    let mut out = HashMap::new();
    for (k, v) in m {
        let c = match v {
            Value::String(s) => parse_color(s),
            Value::Object(o) => o.get("color").or_else(|| o.get("default")).and_then(|x| x.as_str()).and_then(parse_color),
            _ => None,
        };
        if let Some(c) = c {
            out.insert(norm(k), c);
        }
    }
    out
}

fn pick(m: &HashMap<String, Color32>, names: &[&str], fallback: Color32) -> Color32 {
    names.iter().find_map(|n| m.get(*n).copied()).unwrap_or(fallback)
}

fn load_palette(file: &str, dark: bool, base: &Palette) -> Option<Palette> {
    for d in palette_dirs() {
        let p = d.join(file);
        if !p.exists() {
            continue;
        }
        let v = read_json(&p)?;
        let m = flatten(find_scheme(&v, dark)?);
        if m.is_empty() {
            continue;
        }
        return Some(Palette {
            bg: pick(&m, &["background", "bg", "base", "surface"], base.bg),
            surface: pick(&m, &["surfacecontainerlow", "surfacecontainer", "panel", "surface", "card"], base.surface),
            hi: pick(&m, &["surfacecontainerhigh", "surfacehigh", "surfacevariant", "raised"], base.hi),
            top: pick(&m, &["surfacecontainerhighest", "surfacehighest", "secondarycontainer", "primarycontainer"], base.top),
            text: pick(&m, &["onsurface", "onbackground", "foreground", "fg", "text"], base.text),
            dim: pick(&m, &["onsurfacevariant", "muted", "dim", "subtext", "textdim"], base.dim),
            accent: pick(&m, &["primary", "accent"], base.accent),
            on_accent: pick(&m, &["onprimary", "onaccent"], base.on_accent),
            outline: pick(&m, &["outlinevariant", "outline", "line", "border"], base.outline),
            danger: pick(&m, &["error", "danger", "red"], base.danger),
        });
    }
    None
}

// ----------------------------------------------------------------- snapshot

struct Snapshot {
    design: Design,
    dark: bool,
    palette: Palette,
    scale: f32,
    speed: f32,
    system_mode: bool,
    using_edots: bool,
    shell_found: bool,
}

fn system_prefers_dark() -> bool {
    Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .map(|o| !String::from_utf8_lossy(&o.stdout).contains("light"))
        .unwrap_or(true)
}

fn to_hsl(c: Color32) -> (f32, f32, f32) {
    let (r, g, b) = (c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    if (mx - mn).abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if mx == r {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if mx == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Color32 {
    let f = |n: f32| {
        let k = (n + h * 12.0) % 12.0;
        let a = s * l.min(1.0 - l);
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    let q = |x: f32| (x * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(q(f(0.0)), q(f(8.0)), q(f(4.0)))
}

/// Standalone palette: built-in per design, re-tinted by an optional accent.
fn gen_palette(design: Design, dark: bool, accent: Option<u32>) -> Palette {
    let base = builtin(design, dark);
    let Some(a) = accent else { return base };
    let acc = hex(a);
    let (h, _, l) = to_hsl(acc);
    let lum0 = 0.2126 * acc.r() as f32 + 0.7152 * acc.g() as f32 + 0.0722 * acc.b() as f32;
    if design == Design::Nothing {
        return Palette { accent: acc, on_accent: if lum0 > 150.0 { hex(0x101010) } else { hex(0xffffff) }, ..base };
    }
    let tint = match design {
        Design::Material => 0.18,
        Design::Nothing => 0.0,
        Design::Linear => 0.08,
    };
    let n = |l: f32, k: f32| from_hsl(h, tint * k, l);
    let lum = 0.2126 * acc.r() as f32 + 0.7152 * acc.g() as f32 + 0.0722 * acc.b() as f32;
    let _ = l;
    let on = if lum > 150.0 { hex(0x101010) } else { hex(0xffffff) };
    if dark {
        Palette {
            bg: n(0.075, 1.0),
            surface: n(0.105, 1.0),
            hi: n(0.15, 1.0),
            top: n(0.2, 1.0),
            text: n(0.92, 0.5),
            dim: n(0.66, 0.6),
            accent: acc,
            on_accent: on,
            outline: n(0.25, 0.8),
            danger: base.danger,
        }
    } else {
        Palette {
            bg: n(0.98, 1.0),
            surface: n(0.95, 1.0),
            hi: n(0.915, 1.0),
            top: n(0.88, 1.0),
            text: n(0.1, 0.5),
            dim: n(0.38, 0.6),
            accent: acc,
            on_accent: on,
            outline: n(0.82, 0.8),
            danger: base.danger,
        }
    }
}

fn scan(cfg: &Settings) -> Snapshot {
    let mut design = Design::Material;
    let mut mode = String::from("dark");
    let mut scale = None;
    let mut speed = None;
    let mut design_found = false;

    let mut files = json_files(&settings_dirs());
    files.retain(|p| !p.file_name().and_then(|n| n.to_str()).map(|n| n.contains("colors")).unwrap_or(false));
    files.sort_by_key(|p| {
        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        !(n.contains("theme") || n.contains("settings") || n.contains("appearance"))
    });
    let mut shell_found = false;
    if cfg.source != Source::Standalone {
        for f in &files {
            let Some(v) = read_json(f) else { continue };
            if let Some(d) = find_key(&v, "design").and_then(|x| x.as_str()).and_then(Design::parse) {
                design = d;
                design_found = true;
                if let Some(m) = find_key(&v, "mode").and_then(|x| x.as_str()) {
                    mode = m.to_owned();
                }
                scale = find_key(&v, "uiScale").and_then(|x| x.as_f64()).map(|x| (x as f32).clamp(0.75, 2.0));
                speed = find_key(&v, "animationSpeed").and_then(|x| x.as_f64()).map(|x| (x as f32).clamp(0.0, 4.0));
                break;
            }
        }
        shell_found = design_found || palette_dirs().iter().any(|d| d.join("colors.json").exists() || d.join("colors-linear.json").exists());
    }
    let using_edots = match cfg.source {
        Source::Edots => true,
        Source::Standalone => false,
        Source::Auto => shell_found,
    };

    if using_edots {
        let system_mode = mode == "system";
        let dark = match mode.as_str() {
            "light" => false,
            "system" => system_prefers_dark(),
            _ => true,
        };
        let base = builtin(design, dark);
        let palette = match design {
            Design::Material => load_palette("colors.json", dark, &base),
            Design::Linear => load_palette("colors-linear.json", dark, &base),
            Design::Nothing => None,
        }
        .unwrap_or(base);
        Snapshot { design, dark, palette, scale: scale.unwrap_or(cfg.ui_scale), speed: speed.unwrap_or(cfg.anim), system_mode, using_edots, shell_found }
    } else {
        let system_mode = cfg.mode == Mode::System;
        let dark = match cfg.mode {
            Mode::Dark => true,
            Mode::Light => false,
            Mode::System => system_prefers_dark(),
        };
        Snapshot {
            design: cfg.design,
            dark,
            palette: gen_palette(cfg.design, dark, cfg.accent),
            scale: cfg.ui_scale,
            speed: cfg.anim,
            system_mode,
            using_edots,
            shell_found: shell_found || palette_dirs().iter().any(|d| d.join("colors.json").exists() || d.join("colors-linear.json").exists()),
        }
    }
}

// -------------------------------------------------------------------- Theme

pub struct Theme {
    cfg: Settings,
    design: Design,
    dark: bool,
    shape: Shape,
    cur: Palette,
    from: Palette,
    to: Palette,
    t: f32,
    sig: u64,
    checked: Instant,
    reload_now: bool,
    system_mode: bool,
    sys_at: Instant,
    speed: f32,
    scale: f32,
    needs_apply: bool,
    pub using_edots: bool,
    pub shell_found: bool,
}

impl Theme {
    pub fn new(cfg: &Settings) -> Self {
        let s = scan(cfg);
        Self {
            cfg: cfg.clone(),
            design: s.design,
            dark: s.dark,
            shape: shape_of(s.design, cfg.corner),
            cur: s.palette,
            from: s.palette,
            to: s.palette,
            t: 1.0,
            sig: signature(),
            checked: Instant::now(),
            reload_now: false,
            system_mode: s.system_mode,
            sys_at: Instant::now(),
            speed: s.speed,
            scale: s.scale,
            needs_apply: true,
            using_edots: s.using_edots,
            shell_found: s.shell_found,
        }
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn look(&self) -> Look {
        Look { design: self.design, dark: self.dark, p: self.cur, s: self.shape }
    }

    pub fn force_reload(&mut self) {
        self.reload_now = true;
    }

    /// Own settings changed (from the settings panel).
    pub fn reconfigure(&mut self, cfg: &Settings) {
        self.cfg = cfg.clone();
        self.reload_now = true;
    }

    fn reload(&mut self) {
        let s = scan(&self.cfg);
        let shape = shape_of(s.design, self.cfg.corner);
        if s.palette != self.to || s.design != self.design || s.dark != self.dark {
            self.from = self.cur;
            self.to = s.palette;
            self.t = if s.speed < 0.05 { 1.0 } else { 0.0 };
            if self.t >= 1.0 {
                self.cur = s.palette;
            }
        }
        if shape != self.shape || (s.scale - self.scale).abs() > 1e-4 || (s.speed - self.speed).abs() > 1e-4 {
            self.needs_apply = true;
        }
        self.design = s.design;
        self.dark = s.dark;
        self.shape = shape;
        self.system_mode = s.system_mode;
        self.speed = s.speed;
        self.scale = s.scale;
        self.using_edots = s.using_edots;
        self.shell_found = s.shell_found;
        self.needs_apply = true;
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        let sys_due = self.system_mode && self.sys_at.elapsed() >= Duration::from_secs(5);
        let poll = self.using_edots || self.cfg.source == Source::Auto;
        if self.reload_now || (poll && self.checked.elapsed() >= Duration::from_secs(1)) || sys_due {
            self.checked = Instant::now();
            let sig = signature();
            if self.reload_now || sig != self.sig || sys_due {
                self.reload_now = false;
                self.sig = sig;
                self.sys_at = Instant::now();
                self.reload();
            }
        }
        if self.t < 1.0 {
            let dt = ctx.input(|i| i.unstable_dt).min(0.05);
            self.t = (self.t + dt * self.speed.max(0.05) / 0.38).min(1.0);
            let e = 1.0 - (1.0 - self.t).powi(3);
            self.cur = Palette::lerp(&self.from, &self.to, e);
            self.needs_apply = true;
            ctx.request_repaint();
        }
        if self.needs_apply {
            self.needs_apply = false;
            self.apply(ctx);
            ctx.request_repaint();
        }
        let idle = if poll { Duration::from_secs(1) } else { Duration::from_secs(30) };
        ctx.request_repaint_after(idle);
    }

    fn apply(&self, ctx: &egui::Context) {
        let p = &self.cur;
        let l = self.look();
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.bg;
        v.window_fill = p.surface;
        v.extreme_bg_color = p.surface;
        v.faint_bg_color = p.surface;
        v.override_text_color = Some(p.text);
        v.window_stroke = Stroke::new(1.0, p.outline);
        v.window_corner_radius = l.card();
        v.menu_corner_radius = l.cr();
        v.hyperlink_color = p.accent;
        v.selection.bg_fill = mix(p.surface, p.accent, 0.35);
        v.selection.stroke = Stroke::new(1.0, p.accent);
        let shadow = |a: u8| egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(if self.design == Design::Linear { 0 } else { a }),
        };
        v.window_shadow = shadow(90);
        v.popup_shadow = shadow(70);
        let w = &mut v.widgets;
        for (ws, fill) in [
            (&mut w.noninteractive, p.surface),
            (&mut w.inactive, p.hi),
            (&mut w.hovered, p.top),
            (&mut w.active, p.top),
            (&mut w.open, p.top),
        ] {
            ws.bg_fill = fill;
            ws.weak_bg_fill = fill;
            ws.corner_radius = l.cr();
            ws.fg_stroke = Stroke::new(1.0, p.text);
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.outline);
        w.inactive.bg_stroke = Stroke::NONE;
        w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
        w.active.bg_stroke = Stroke::new(1.0, p.accent);
        ctx.set_visuals(v);
        let anim = if self.speed < 0.05 { 0.0 } else { 0.12 / self.speed };
        ctx.style_mut(|s| s.animation_time = anim);
        if (ctx.zoom_factor() - self.scale).abs() > 0.001 {
            ctx.set_zoom_factor(self.scale);
        }
    }
}
