use crate::{
    config::{Settings, Start},
    fsx::{self, Entry, Job, Kind, Op, Place, SortKey},
    icons::{self, Ico},
    ipc,
    theme::{mix, Design, Look, Theme},
    thumbs::Thumbs,
};
use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align, Align2, Color32, Context, FontId, Frame, Id, Key, Margin, Modifiers, Pos2, Rect, Response,
    Sense, Stroke, StrokeKind, Ui,
};
use std::{
    collections::HashSet,
    io,
    path::{Component, Path, PathBuf},
    sync::mpsc::Receiver,
    time::SystemTime,
};

mod settings_ui;

#[derive(Clone, Copy, PartialEq)]
enum View {
    List,
    Grid,
}

struct Tab {
    path: PathBuf,
    back: Vec<PathBuf>,
    fwd: Vec<PathBuf>,
    entries: Vec<Entry>,
    vis: Vec<usize>,
    dirty: bool,
    loading: Option<Receiver<io::Result<Vec<Entry>>>>,
    error: Option<String>,
    sel: HashSet<PathBuf>,
    anchor: usize,
    cursor: Option<usize>,
    filter: String,
    loaded_at: f64,
    fresh: bool,
    mtime: Option<SystemTime>,
    off: f32,
    view_h: f32,
    want_scroll: Option<f32>,
}

impl Tab {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            back: vec![],
            fwd: vec![],
            entries: vec![],
            vis: vec![],
            dirty: false,
            loading: None,
            error: None,
            sel: HashSet::new(),
            anchor: 0,
            cursor: None,
            filter: String::new(),
            loaded_at: -10.0,
            fresh: true,
            mtime: None,
            off: 0.0,
            view_h: 400.0,
            want_scroll: None,
        }
    }
    fn at(&self, pos: usize) -> &Entry {
        &self.entries[self.vis[pos]]
    }
    fn title(&self) -> String {
        if self.path == fsx::home() {
            "Home".into()
        } else {
            self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())
        }
    }
}

enum Act {
    Go(PathBuf),
    NewTab(PathBuf),
    Open(PathBuf),
    Back,
    Forward,
    Up,
    Refresh,
    Copy,
    Cut,
    Paste(Option<PathBuf>),
    Trash,
    DeleteAsk,
    Rename(PathBuf),
    NewFolder,
    NewFile,
    SelectAll,
    Props,
    CopyPath,
    EmptyTrash,
    CloseTab(usize),
    SwitchTab(usize),
    AddTab,
}

enum Dialog {
    Confirm { title: String, paths: Vec<PathBuf> },
    Props(Vec<PathBuf>),
}

struct AddrEdit {
    buf: String,
    first: bool,
    sugg: Vec<PathBuf>,
    sugg_for: String,
    sel: usize,
    nav: bool,
}

struct Tmp {
    hex: String,
    start: String,
    ui_font: String,
    mono_font: String,
    scale: f32,
}

impl Tmp {
    fn from(c: &Settings) -> Self {
        Self {
            hex: c.accent.map(|a| format!("#{a:06x}")).unwrap_or_default(),
            start: c.start_path.clone(),
            ui_font: c.ui_font.clone(),
            mono_font: c.mono_font.clone(),
            scale: c.ui_scale,
        }
    }
}

pub struct App {
    cfg: Settings,
    settings_open: bool,
    cfg_changed: bool,
    tmp: Tmp,
    fonts_applied: (String, String),
    theme: Theme,
    tabs: Vec<Tab>,
    active: usize,
    view: View,
    sort: SortKey,
    asc: bool,
    hidden: bool,
    places: Vec<Place>,
    mounts: Vec<Place>,
    mounts_at: f64,
    clip: Option<(Vec<PathBuf>, bool)>,
    addr: Option<AddrEdit>,
    rename: Option<(PathBuf, String, bool)>,
    dialog: Option<Dialog>,
    toasts: Vec<(String, f64, bool)>,
    jobs: Vec<Job>,
    acts: Vec<Act>,
    ipc: Receiver<ipc::Msg>,
    thumbs: Thumbs,
    grid_cols: usize,
    focus_search: bool,
    sugg_rect: Rect,
    pending: Option<(PathBuf, bool)>,
    checked_at: f64,
    title: String,
}

// ------------------------------------------------------------------ helpers

fn clean(p: PathBuf) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            o => out.push(o.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from("/")
    } else {
        out
    }
}

fn resolve(base: &Path, input: &str) -> PathBuf {
    let s = input.trim();
    let p = if s == "~" || s.starts_with("~/") {
        fsx::home().join(s.trim_start_matches('~').trim_start_matches('/'))
    } else if Path::new(s).is_absolute() {
        PathBuf::from(s)
    } else {
        base.join(s)
    };
    clean(p)
}

fn completions(base: &Path, buf: &str) -> Vec<PathBuf> {
    let full = resolve(base, buf);
    let (dir, prefix) = if buf.ends_with('/') || buf.trim().is_empty() {
        (full, String::new())
    } else {
        let Some(par) = full.parent() else { return vec![] };
        (par.to_path_buf(), full.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default())
    };
    let Ok(rd) = std::fs::read_dir(&dir) else { return vec![] };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.starts_with(&prefix) && (prefix.starts_with('.') || !n.starts_with('.'))
        })
        .map(|e| e.path())
        .collect();
    v.sort_by(|a, b| fsx::natord(&a.to_string_lossy(), &b.to_string_lossy()));
    v.truncate(8);
    v
}

fn select_range(ctx: &Context, id: Id, from: usize, to: usize) {
    use egui::text::{CCursor, CCursorRange};
    if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(from), CCursor::new(to))));
        st.store(ctx, id);
    }
}

fn paint_item_bg(ui: &Ui, rect: Rect, l: &Look, hov: f32, sel: f32, alpha: f32) {
    let p = ui.painter();
    let r = rect.shrink2(vec2(2.0, 1.0));
    match l.design {
        Design::Material => {
            let c = mix(mix(l.p.bg, l.p.hi, hov * 0.8), l.p.accent, 0.24 * sel);
            if c != l.p.bg {
                p.rect_filled(r, l.cr(), c.gamma_multiply(alpha.max(0.01)));
            }
        }
        Design::Nothing => {
            if hov.max(sel) > 0.01 {
                p.rect_filled(r, l.cr(), mix(l.p.bg, l.p.hi, hov.max(sel)));
            }
            if sel > 0.01 {
                p.rect_stroke(r, l.cr(), Stroke::new(1.0, l.p.text.gamma_multiply(0.5 * sel)), StrokeKind::Inside);
                p.circle_filled(pos2(r.left() + 7.0, r.center().y), 2.5 * sel, l.p.accent);
            }
        }
        Design::Linear => {
            if hov.max(sel) > 0.01 {
                p.rect_filled(r, l.cr(), mix(mix(l.p.bg, l.p.hi, hov), l.p.accent, 0.13 * sel));
            }
            if sel > 0.01 {
                p.rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), 0.0, l.p.accent.gamma_multiply(sel));
            }
            p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, l.p.outline.gamma_multiply(0.35 * alpha)));
        }
    }
}

struct Cols {
    name_max: f32,
    size_r: Option<f32>,
    mod_l: Option<f32>,
    type_l: Option<f32>,
}

fn cols(rect: Rect) -> Cols {
    let w = rect.width();
    let mut x = rect.right() - 14.0;
    let mut c = Cols { name_max: 0.0, size_r: None, mod_l: None, type_l: None };
    if w > 760.0 {
        x -= 96.0;
        c.type_l = Some(x);
        x -= 8.0;
    }
    if w > 540.0 {
        x -= 140.0;
        c.mod_l = Some(x);
        x -= 8.0;
    }
    if w > 380.0 {
        c.size_r = Some(x - 4.0);
        x -= 84.0;
    }
    c.name_max = x - 8.0;
    c
}

fn icon_btn(ui: &mut Ui, l: &Look, ico: Ico, enabled: bool, active: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), if enabled { Sense::click() } else { Sense::hover() });
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && enabled, 0.12);
    let a = ui.ctx().animate_bool_with_time(resp.id.with("a"), active, 0.15);
    let p = ui.painter();
    let bg = mix(mix(l.p.bg, l.p.hi, h), l.p.accent, 0.2 * a);
    match l.design {
        Design::Material => {
            p.rect_filled(rect, l.cr(), bg);
        }
        Design::Nothing => {
            p.circle_filled(rect.center(), 17.0, bg);
            if a > 0.01 {
                p.circle_stroke(rect.center(), 16.0, Stroke::new(1.0, l.p.accent.gamma_multiply(a)));
            }
        }
        Design::Linear => {
            p.rect_filled(rect, l.cr(), bg);
            p.rect_stroke(rect, l.cr(), Stroke::new(1.0, mix(l.p.outline, l.p.accent, h.max(a))), StrokeKind::Inside);
        }
    }
    let col = if !enabled {
        l.p.dim.gamma_multiply(0.4)
    } else if active {
        l.p.accent
    } else {
        l.p.text
    };
    icons::glyph(p, rect.center(), ico, col, 17.0);
    resp.on_hover_text(tip)
}

fn text_at(ui: &Ui, clip: Rect, pos: Pos2, al: Align2, s: &str, f: FontId, c: Color32) {
    ui.painter().with_clip_rect(clip).text(pos, al, s, f, c);
}

// ---------------------------------------------------------------------- App

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, start: Option<PathBuf>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let cfg = Settings::load();
        setup_fonts(&ctx, &cfg.ui_font, &cfg.mono_font);
        ctx.style_mut(|s| s.spacing.item_spacing = vec2(8.0, 6.0));
        let start = start.unwrap_or_else(|| match cfg.start {
            Start::Last if Path::new(&cfg.last_dir).is_dir() => PathBuf::from(&cfg.last_dir),
            Start::Custom if Path::new(&cfg.start_path).is_dir() => PathBuf::from(&cfg.start_path),
            _ => fsx::home(),
        });
        let mut app = Self {
            theme: Theme::new(&cfg),
            settings_open: false,
            cfg_changed: false,
            tmp: Tmp::from(&cfg),
            fonts_applied: (cfg.ui_font.clone(), cfg.mono_font.clone()),
            tabs: vec![Tab::new(start.clone())],
            active: 0,
            view: if cfg.view_grid { View::Grid } else { View::List },
            sort: cfg.sort,
            asc: !cfg.sort_desc,
            hidden: cfg.show_hidden,
            places: fsx::user_places(),
            mounts: fsx::mounts(),
            mounts_at: 0.0,
            clip: None,
            addr: None,
            rename: None,
            dialog: None,
            toasts: vec![],
            jobs: vec![],
            acts: vec![],
            ipc: ipc::listen(ctx.clone()),
            thumbs: Thumbs::new(ctx.clone()),
            grid_cols: 4,
            focus_search: false,
            sugg_rect: Rect::NOTHING,
            pending: None,
            checked_at: 0.0,
            title: String::new(),
            cfg,
        };
        app.load(0, &ctx);
        app
    }

    fn fade(&self, now: f64, a: usize, delay: f32, dur: f32) -> f32 {
        let sp = self.theme.speed();
        if sp < 0.05 {
            return 1.0;
        }
        let x = (((now - self.tabs[a].loaded_at) as f32 * sp - delay) / dur).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    fn apply_cfg(&mut self, ctx: &Context) {
        self.view = if self.cfg.view_grid { View::Grid } else { View::List };
        self.sort = self.cfg.sort;
        self.asc = !self.cfg.sort_desc;
        self.hidden = self.cfg.show_hidden;
        self.rebuild_all();
        self.theme.reconfigure(&self.cfg);
        let f = (self.cfg.ui_font.clone(), self.cfg.mono_font.clone());
        if f != self.fonts_applied {
            setup_fonts(ctx, &f.0, &f.1);
            self.fonts_applied = f;
        }
        self.cfg.save();
    }

    fn sync_cfg(&mut self) {
        let mut ch = false;
        let cur = (self.view == View::Grid, self.sort, !self.asc, self.hidden);
        if cur != (self.cfg.view_grid, self.cfg.sort, self.cfg.sort_desc, self.cfg.show_hidden) {
            (self.cfg.view_grid, self.cfg.sort, self.cfg.sort_desc, self.cfg.show_hidden) = cur;
            ch = true;
        }
        let d = self.t().path.to_string_lossy().into_owned();
        if d != self.cfg.last_dir {
            self.cfg.last_dir = d;
            ch = true;
        }
        if ch {
            self.cfg.save();
        }
    }

    fn t(&self) -> &Tab {
        &self.tabs[self.active]
    }
    fn tm(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    fn toast(&mut self, ctx: &Context, s: impl Into<String>, err: bool) {
        let now = ctx.input(|i| i.time);
        self.toasts.push((s.into(), now, err));
        ctx.request_repaint();
    }

    fn load(&mut self, idx: usize, ctx: &Context) {
        let p = self.tabs[idx].path.clone();
        self.tabs[idx].loading = Some(fsx::spawn_read(p, ctx.clone()));
    }

    fn go(&mut self, path: PathBuf, push: bool, ctx: &Context) {
        let a = self.active;
        let t = &mut self.tabs[a];
        if push && t.path != path {
            let old = t.path.clone();
            t.back.push(old);
            t.fwd.clear();
        }
        t.path = path;
        t.sel.clear();
        t.cursor = None;
        t.filter.clear();
        t.error = None;
        t.fresh = true;
        t.want_scroll = Some(0.0);
        self.rename = None;
        self.load(a, ctx);
    }

    fn navigate(&mut self, path: PathBuf, ctx: &Context) {
        if path.is_dir() {
            self.go(path, true, ctx);
        } else if path.exists() {
            fsx::open_external(&path);
        } else {
            self.toast(ctx, format!("Path not found: {}", path.display()), true);
        }
    }

    fn rebuild_all(&mut self) {
        let (h, k, asc) = (self.hidden, self.sort, self.asc);
        for t in &mut self.tabs {
            t.dirty = true;
            let _ = (h, k, asc);
        }
    }

    fn rebuild(t: &mut Tab, hidden: bool, key: SortKey, asc: bool) {
        let f = t.filter.to_lowercase();
        let mut v: Vec<usize> = (0..t.entries.len())
            .filter(|&i| {
                let e = &t.entries[i];
                (hidden || !e.hidden) && (f.is_empty() || e.name.to_lowercase().contains(&f))
            })
            .collect();
        fsx::sort_entries(&mut v, &t.entries, key, asc);
        t.vis = v;
        t.dirty = false;
        let present: HashSet<&PathBuf> = t.vis.iter().map(|&i| &t.entries[i].path).collect();
        t.sel.retain(|p| present.contains(p));
        t.cursor = t.cursor.filter(|&c| c < t.vis.len());
    }

    fn selected(&self) -> Vec<PathBuf> {
        let t = self.t();
        t.vis.iter().map(|&i| &t.entries[i]).filter(|e| t.sel.contains(&e.path)).map(|e| e.path.clone()).collect()
    }

    fn select_only(&mut self, pos: usize) {
        let t = self.tm();
        let p = t.at(pos).path.clone();
        t.sel.clear();
        t.sel.insert(p);
        t.anchor = pos;
        t.cursor = Some(pos);
    }

    fn click_select(&mut self, pos: usize, m: Modifiers) {
        let t = self.tm();
        if m.command {
            let p = t.at(pos).path.clone();
            if !t.sel.remove(&p) {
                t.sel.insert(p);
            }
            t.anchor = pos;
            t.cursor = Some(pos);
        } else if m.shift {
            let (a, b) = (t.anchor.min(pos), t.anchor.max(pos));
            t.sel.clear();
            for q in a..=b.min(t.vis.len().saturating_sub(1)) {
                let p = t.at(q).path.clone();
                t.sel.insert(p);
            }
            t.cursor = Some(pos);
        } else {
            self.select_only(pos);
        }
    }

    fn move_cursor(&mut self, delta: isize, extend: bool, row_h: f32) {
        let cols = if self.view == View::Grid { self.grid_cols.max(1) } else { 1 };
        let t = self.tm();
        if t.vis.is_empty() {
            return;
        }
        let cur = t.cursor.unwrap_or(0) as isize;
        let next = if t.cursor.is_none() { 0 } else { (cur + delta).clamp(0, t.vis.len() as isize - 1) };
        let next = next as usize;
        if extend {
            let (a, b) = (t.anchor.min(next), t.anchor.max(next));
            t.sel.clear();
            for q in a..=b {
                let p = t.at(q).path.clone();
                t.sel.insert(p);
            }
            t.cursor = Some(next);
        } else {
            self.select_only(next);
        }
        let t = self.tm();
        let top = (next / cols) as f32 * row_h;
        if top < t.off {
            t.want_scroll = Some(top);
        } else if top + row_h > t.off + t.view_h {
            t.want_scroll = Some(top + row_h - t.view_h);
        }
    }

    // ------------------------------------------------------------- polling

    fn poll(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        self.thumbs.poll(ctx);

        for i in 0..self.tabs.len() {
            let res = self.tabs[i].loading.as_ref().and_then(|rx| rx.try_recv().ok());
            if let Some(r) = res {
                let t = &mut self.tabs[i];
                t.loading = None;
                match r {
                    Ok(v) => {
                        t.entries = v;
                        t.error = None;
                    }
                    Err(e) => {
                        t.entries.clear();
                        t.error = Some(e.to_string());
                    }
                }
                if t.fresh {
                    t.loaded_at = now;
                    t.fresh = false;
                }
                t.mtime = std::fs::metadata(&t.path).and_then(|m| m.modified()).ok();
                t.dirty = true;
            }
        }
        for t in &mut self.tabs {
            if t.dirty {
                Self::rebuild(t, self.hidden, self.sort, self.asc);
            }
        }
        if let Some((p, ren)) = self.pending.take() {
            let pos = self.t().vis.iter().position(|&i| self.t().entries[i].path == p);
            match pos {
                Some(pos) => {
                    self.select_only(pos);
                    if ren {
                        let n = self.t().at(pos).name.clone();
                        self.rename = Some((p, n, true));
                    }
                }
                None => self.pending = Some((p, ren)),
            }
        }

        // jobs
        let mut finished = vec![];
        for (i, j) in self.jobs.iter().enumerate() {
            if let Ok(r) = j.rx.try_recv() {
                finished.push((i, r));
            }
        }
        for (i, r) in finished.into_iter().rev() {
            let j = self.jobs.remove(i);
            match r {
                Ok(n) => {
                    let verb = match j.op {
                        Op::Copy => "Copied",
                        Op::Move => "Moved",
                        Op::Trash => "Moved to trash:",
                        Op::Delete => "Deleted",
                    };
                    self.toast(ctx, format!("{verb} {n} item(s)"), false);
                }
                Err(e) => self.toast(ctx, e, true),
            }
            for k in 0..self.tabs.len() {
                self.load(k, ctx);
            }
        }
        if !self.jobs.is_empty() {
            ctx.request_repaint();
        }

        // auto refresh when the directory changes on disk
        if now - self.checked_at > 1.2 {
            self.checked_at = now;
            let a = self.active;
            let t = &self.tabs[a];
            if t.loading.is_none() && self.rename.is_none() {
                let m = std::fs::metadata(&t.path).and_then(|m| m.modified()).ok();
                if m != t.mtime {
                    self.load(a, ctx);
                }
            }
        }
        if now - self.mounts_at > 8.0 {
            self.mounts_at = now;
            self.mounts = fsx::mounts();
        }

        // ipc
        while let Ok(m) = self.ipc.try_recv() {
            match m {
                ipc::Msg::Open(p) => self.acts.push(Act::Go(p)),
                ipc::Msg::Tab(p) => self.acts.push(Act::NewTab(p)),
                ipc::Msg::Theme => self.theme.force_reload(),
                ipc::Msg::Focus => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
            }
        }
        self.toasts.retain(|t| now - t.1 < 3.2);
        if !self.toasts.is_empty() {
            ctx.request_repaint();
        }

        let title = format!("{} — Edots Files", self.t().title());
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    // ------------------------------------------------------------ shortcuts

    fn handle_keys(&mut self, ctx: &Context) {
        if ctx.wants_keyboard_input() || self.dialog.is_some() || self.addr.is_some() || self.rename.is_some() {
            return;
        }
        let row_h = if self.view == View::Grid { 124.0 } else { self.theme.look().s.row_h };
        let cols = self.grid_cols as isize;
        let grid = self.view == View::Grid;
        let mut acts: Vec<Act> = vec![];
        let (mut mv, mut extend) = (0isize, false);
        let mut addr = false;
        let mut hidden = false;
        let mut search = false;
        let mut settings = false;
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::COMMAND, Key::Comma) {
                settings = true;
            }
            let c = Modifiers::COMMAND;
            let cs = Modifiers::COMMAND | Modifiers::SHIFT;
            if i.consume_key(cs, Key::N) {
                acts.push(Act::NewFolder);
            }
            if i.consume_key(c, Key::L) || i.consume_key(Modifiers::ALT, Key::D) {
                addr = true;
            }
            if i.consume_key(c, Key::F) {
                search = true;
            }
            if i.consume_key(c, Key::H) {
                hidden = true;
            }
            if i.consume_key(c, Key::T) {
                acts.push(Act::AddTab);
            }
            if i.consume_key(c, Key::W) {
                acts.push(Act::CloseTab(usize::MAX));
            }
            if i.consume_key(c, Key::A) {
                acts.push(Act::SelectAll);
            }
            let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy)) | i.consume_key(c, Key::C);
            let cut = i.events.iter().any(|e| matches!(e, egui::Event::Cut)) | i.consume_key(c, Key::X);
            let paste = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))) | i.consume_key(c, Key::V);
            if copy {
                acts.push(Act::Copy);
            }
            if cut {
                acts.push(Act::Cut);
            }
            if paste {
                acts.push(Act::Paste(None));
            }
            if i.consume_key(Modifiers::SHIFT, Key::Delete) {
                acts.push(Act::DeleteAsk);
            }
            if i.consume_key(Modifiers::NONE, Key::Delete) {
                acts.push(Act::Trash);
            }
            if i.consume_key(Modifiers::NONE, Key::F2) {
                acts.push(Act::Rename(PathBuf::new()));
            }
            if i.consume_key(Modifiers::NONE, Key::F5) {
                acts.push(Act::Refresh);
            }
            if i.consume_key(Modifiers::ALT, Key::ArrowLeft) {
                acts.push(Act::Back);
            }
            if i.consume_key(Modifiers::ALT, Key::ArrowRight) {
                acts.push(Act::Forward);
            }
            if i.consume_key(Modifiers::ALT, Key::ArrowUp) || i.consume_key(Modifiers::NONE, Key::Backspace) {
                acts.push(Act::Up);
            }
            if i.consume_key(Modifiers::ALT, Key::ArrowDown) || i.consume_key(Modifiers::NONE, Key::Enter) {
                acts.push(Act::Open(PathBuf::new()));
            }
            if i.consume_key(c, Key::Tab) {
                acts.push(Act::SwitchTab(usize::MAX));
            }
            for (key, d) in [(Key::ArrowDown, if grid { cols } else { 1 }), (Key::ArrowUp, if grid { -cols } else { -1 })] {
                if i.consume_key(Modifiers::SHIFT, key) {
                    mv = d;
                    extend = true;
                } else if i.consume_key(Modifiers::NONE, key) {
                    mv = d;
                }
            }
            if grid {
                for (key, d) in [(Key::ArrowRight, 1), (Key::ArrowLeft, -1)] {
                    if i.consume_key(Modifiers::SHIFT, key) {
                        mv = d;
                        extend = true;
                    } else if i.consume_key(Modifiers::NONE, key) {
                        mv = d;
                    }
                }
            }
            if i.consume_key(Modifiers::NONE, Key::Home) {
                mv = -100_000;
            }
            if i.consume_key(Modifiers::NONE, Key::End) {
                mv = 100_000;
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                acts.push(Act::Go(PathBuf::from("\0clear")));
            }
        });
        if addr {
            let s = self.t().path.to_string_lossy().into_owned();
            self.addr = Some(AddrEdit { buf: s, first: true, sugg: vec![], sugg_for: "\0".into(), sel: 0, nav: false });
        }
        if search {
            self.focus_search = true;
        }
        if settings {
            self.settings_open = !self.settings_open;
        }
        if hidden {
            self.hidden = !self.hidden;
            self.rebuild_all();
        }
        if mv != 0 {
            self.move_cursor(mv, extend, row_h);
        }
        self.acts.extend(acts);
    }

    // ----------------------------------------------------------------- acts

    fn run_acts(&mut self, ctx: &Context) {
        let acts = std::mem::take(&mut self.acts);
        for a in acts {
            match a {
                Act::Go(p) => {
                    if p == Path::new("\0clear") {
                        if self.settings_open {
                            self.settings_open = false;
                            continue;
                        }
                        let t = self.tm();
                        if !t.filter.is_empty() {
                            t.filter.clear();
                            t.dirty = true;
                        } else {
                            t.sel.clear();
                        }
                    } else {
                        self.navigate(p, ctx);
                    }
                }
                Act::NewTab(p) => {
                    if p.is_dir() {
                        self.tabs.push(Tab::new(p));
                        self.active = self.tabs.len() - 1;
                        self.load(self.active, ctx);
                    } else if !p.as_os_str().is_empty() {
                        self.toast(ctx, format!("Not a folder: {}", p.display()), true);
                    }
                }
                Act::AddTab => {
                    let p = self.t().path.clone();
                    self.tabs.push(Tab::new(p));
                    self.active = self.tabs.len() - 1;
                    self.load(self.active, ctx);
                }
                Act::CloseTab(i) => {
                    let i = if i == usize::MAX { self.active } else { i };
                    if self.tabs.len() > 1 && i < self.tabs.len() {
                        self.tabs.remove(i);
                        if self.active >= self.tabs.len() || self.active > i {
                            self.active = self.active.saturating_sub(1).min(self.tabs.len() - 1);
                        }
                    } else if self.tabs.len() == 1 {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Act::SwitchTab(i) => {
                    self.active = if i == usize::MAX { (self.active + 1) % self.tabs.len() } else { i.min(self.tabs.len() - 1) };
                }
                Act::Open(p) => {
                    let targets = if p.as_os_str().is_empty() { self.selected() } else { vec![p] };
                    if targets.len() == 1 {
                        self.navigate(targets[0].clone(), ctx);
                    } else {
                        for p in targets {
                            if p.is_dir() {
                                self.acts.push(Act::NewTab(p));
                            } else {
                                fsx::open_external(&p);
                            }
                        }
                    }
                }
                Act::Back => {
                    if let Some(p) = self.t().back.last().cloned() {
                        let t = self.tm();
                        t.back.pop();
                        let cur = t.path.clone();
                        t.fwd.push(cur);
                        self.go(p, false, ctx);
                    }
                }
                Act::Forward => {
                    if let Some(p) = self.t().fwd.last().cloned() {
                        let t = self.tm();
                        t.fwd.pop();
                        let cur = t.path.clone();
                        t.back.push(cur);
                        self.go(p, false, ctx);
                    }
                }
                Act::Up => {
                    if let Some(par) = self.t().path.parent().map(|p| p.to_path_buf()) {
                        self.go(par, true, ctx);
                    }
                }
                Act::Refresh => {
                    self.mounts = fsx::mounts();
                    self.load(self.active, ctx);
                }
                Act::Copy | Act::Cut => {
                    let cut = matches!(a, Act::Cut);
                    let s = self.selected();
                    if !s.is_empty() {
                        self.toast(ctx, format!("{} {} item(s)", if cut { "Cut" } else { "Copied" }, s.len()), false);
                        self.clip = Some((s, cut));
                    }
                }
                Act::Paste(dest) => {
                    if let Some((paths, cut)) = self.clip.clone() {
                        let dest = dest.unwrap_or_else(|| self.t().path.clone());
                        let op = if cut { Op::Move } else { Op::Copy };
                        self.jobs.push(fsx::spawn_job(op, paths, Some(dest), ctx.clone()));
                        if cut {
                            self.clip = None;
                        }
                    }
                }
                Act::Trash => {
                    let s = self.selected();
                    if s.is_empty() {
                        continue;
                    }
                    if self.t().path.starts_with(fsx::trash_base()) {
                        self.dialog = Some(Dialog::Confirm { title: format!("Delete {} item(s) permanently?", s.len()), paths: s });
                    } else {
                        self.jobs.push(fsx::spawn_job(Op::Trash, s, None, ctx.clone()));
                    }
                }
                Act::DeleteAsk => {
                    let s = self.selected();
                    if !s.is_empty() {
                        self.dialog = Some(Dialog::Confirm { title: format!("Delete {} item(s) permanently?", s.len()), paths: s });
                    }
                }
                Act::EmptyTrash => {
                    let base = fsx::trash_base();
                    let mut v = vec![];
                    for sub in ["files", "info"] {
                        if let Ok(rd) = std::fs::read_dir(base.join(sub)) {
                            v.extend(rd.flatten().map(|e| e.path()));
                        }
                    }
                    if !v.is_empty() {
                        self.dialog = Some(Dialog::Confirm { title: "Empty the trash?".into(), paths: v });
                    }
                }
                Act::Rename(p) => {
                    let p = if p.as_os_str().is_empty() { self.selected().into_iter().next() } else { Some(p) };
                    if let Some(p) = p {
                        let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        self.rename = Some((p, n, true));
                    }
                }
                Act::NewFolder | Act::NewFile => {
                    let is_dir = matches!(a, Act::NewFolder);
                    let base = self.t().path.join(if is_dir { "New folder" } else { "New file" });
                    let target = fsx::unique_path(&base);
                    let r = if is_dir { std::fs::create_dir(&target) } else { std::fs::File::create(&target).map(|_| ()) };
                    match r {
                        Ok(()) => {
                            self.pending = Some((target, true));
                            self.load(self.active, ctx);
                        }
                        Err(e) => self.toast(ctx, e.to_string(), true),
                    }
                }
                Act::SelectAll => {
                    let t = self.tm();
                    let all: Vec<PathBuf> = t.vis.iter().map(|&i| t.entries[i].path.clone()).collect();
                    t.sel = all.into_iter().collect();
                }
                Act::Props => {
                    let s = self.selected();
                    let s = if s.is_empty() { vec![self.t().path.clone()] } else { s };
                    self.dialog = Some(Dialog::Props(s));
                }
                Act::CopyPath => {
                    let s = self.selected();
                    let txt = s.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n");
                    ctx.copy_text(txt);
                    self.toast(ctx, "Path copied", false);
                }
            }
        }
    }

    fn do_rename(&mut self, ctx: &Context, old: PathBuf, new: String) {
        let new = new.trim().to_owned();
        let name = old.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if new.is_empty() || new == name {
            return;
        }
        if new.contains('/') {
            self.toast(ctx, "Name cannot contain “/”", true);
            return;
        }
        let target = old.with_file_name(&new);
        if target.exists() {
            self.toast(ctx, format!("“{new}” already exists"), true);
            return;
        }
        match std::fs::rename(&old, &target) {
            Ok(()) => {
                self.pending = Some((target, false));
                self.load(self.active, ctx);
            }
            Err(e) => self.toast(ctx, e.to_string(), true),
        }
    }

    // ------------------------------------------------------------------ UI

    fn ui_sidebar(&mut self, ui: &mut Ui, l: &Look) {
        ui.add_space(6.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let p = ui.painter();
        let badge = Rect::from_min_size(r.min + vec2(6.0, 4.0), vec2(30.0, 30.0));
        match l.design {
            Design::Material => {
                p.rect_filled(badge, l.cr(), l.p.accent);
            }
            Design::Nothing => {
                p.circle_stroke(badge.center(), 14.0, Stroke::new(1.2, l.p.text));
                p.circle_filled(badge.center() + vec2(7.0, -7.0), 2.5, l.p.accent);
            }
            Design::Linear => {
                p.rect_stroke(badge, l.cr(), Stroke::new(1.2, l.p.accent), StrokeKind::Inside);
            }
        }
        let bc = if l.design == Design::Material { l.p.on_accent } else { l.p.text };
        p.text(badge.center(), Align2::CENTER_CENTER, "E", l.label(15.0), bc);
        p.text(pos2(badge.right() + 10.0, badge.center().y), Align2::LEFT_CENTER, l.caps("Files"), l.label(16.0), l.p.text);
        ui.add_space(8.0);

        let h = (ui.available_height() - 46.0).max(80.0);
        egui::ScrollArea::vertical().max_height(h).auto_shrink([false, false]).show(ui, |ui| {
            self.side_section(ui, l, "Places");
            let places: Vec<(String, PathBuf, &'static str, Option<(u64, u64)>)> =
                self.places.iter().map(|p| (p.name.clone(), p.path.clone(), p.glyph, p.usage)).collect();
            for (n, path, g, u) in places {
                self.side_item(ui, l, g, &n, path, u);
            }
            if !self.mounts.is_empty() {
                ui.add_space(10.0);
                self.side_section(ui, l, "Devices");
                let m: Vec<(String, PathBuf, &'static str, Option<(u64, u64)>)> =
                    self.mounts.iter().map(|p| (p.name.clone(), p.path.clone(), p.glyph, p.usage)).collect();
                for (n, path, g, u) in m {
                    self.side_item(ui, l, g, &n, path, u);
                }
            }
        });
        ui.add_space(4.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let id = Id::new("side_settings");
        let resp = ui.interact(rect, id, Sense::click());
        let hov = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
        let sel = ui.ctx().animate_bool_with_time(id.with("s"), self.settings_open, 0.18);
        paint_item_bg(ui, rect, l, hov, sel, 1.0);
        let col = mix(l.p.dim, l.p.text, hov.max(sel));
        icons::glyph(ui.painter(), pos2(rect.left() + 22.0, rect.center().y), Ico::Gear, if self.settings_open { l.p.accent } else { col }, 17.0);
        text_at(ui, rect, pos2(rect.left() + 40.0, rect.center().y), Align2::LEFT_CENTER, "Settings", l.font(14.0), col);
        if resp.on_hover_text("Ctrl+,").clicked() {
            self.settings_open = !self.settings_open;
        }
    }

    fn side_section(&self, ui: &mut Ui, l: &Look, name: &str) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        ui.painter().text(r.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, l.caps(name), l.label(11.5), l.p.dim);
    }

    fn side_item(&mut self, ui: &mut Ui, l: &Look, glyph: &str, name: &str, path: PathBuf, usage: Option<(u64, u64)>) {
        let h = if usage.is_some() { 48.0 } else { 36.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let id = ui.id().with(("place", &path));
        let resp = ui.interact(rect, id, Sense::click());
        let active = self.t().path == path;
        let hov = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
        let sel = ui.ctx().animate_bool_with_time(id.with("s"), active, 0.18);
        paint_item_bg(ui, rect, l, hov, sel, 1.0);
        let col = mix(l.p.dim, l.p.text, hov.max(sel));
        let icol = if active { l.p.accent } else { col };
        let cy = if usage.is_some() { rect.top() + 18.0 } else { rect.center().y };
        let p = ui.painter();
        p.text(pos2(rect.left() + 22.0, cy), Align2::CENTER_CENTER, glyph, FontId::proportional(16.0), icol);
        text_at(ui, rect, pos2(rect.left() + 40.0, cy), Align2::LEFT_CENTER, name, l.font(14.0), col);
        if let Some((total, free)) = usage {
            let used = 1.0 - free as f32 / total.max(1) as f32;
            let bar = Rect::from_min_size(pos2(rect.left() + 40.0, rect.bottom() - 11.0), vec2(rect.width() - 56.0, 3.0));
            let r = if l.design == Design::Linear { 0 } else { 2 };
            let p = ui.painter();
            p.rect_filled(bar, r, l.p.outline);
            let w = bar.width() * used.clamp(0.0, 1.0);
            let c = if used > 0.9 { l.p.danger } else { l.p.accent };
            p.rect_filled(Rect::from_min_size(bar.min, vec2(w, 3.0)), r, c);
        }
        if resp.clicked() {
            self.acts.push(Act::Go(path.clone()));
        }
        if resp.middle_clicked() {
            self.acts.push(Act::NewTab(path));
        }
    }

    fn ui_tabs(&mut self, ui: &mut Ui, l: &Look) {
        let n = self.tabs.len();
        let total = ui.available_width() - 44.0;
        let tw = (total / n as f32).clamp(96.0, 190.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for i in 0..n {
                let (rect, _) = ui.allocate_exact_size(vec2(tw, 32.0), Sense::hover());
                let id = Id::new(("tab", i));
                let resp = ui.interact(rect, id, Sense::click());
                let active = i == self.active;
                let a = ui.ctx().animate_bool_with_time(id.with("a"), active, 0.18);
                let h = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
                let bg = mix(l.p.surface, l.p.bg, a.max(h * 0.5));
                let p = ui.painter();
                match l.design {
                    Design::Material => {
                        p.rect_filled(rect, l.cr(), mix(l.p.surface, l.p.hi, a.max(h * 0.6)));
                    }
                    Design::Nothing => {
                        p.rect_filled(rect, l.cr(), bg);
                        if a > 0.01 {
                            p.circle_filled(pos2(rect.left() + 10.0, rect.center().y), 2.6 * a, l.p.accent);
                        }
                    }
                    Design::Linear => {
                        p.rect_filled(rect, l.cr(), mix(l.p.surface, l.p.bg, a.max(h * 0.5)));
                        p.rect_filled(Rect::from_min_size(rect.min, vec2(rect.width() * a, 2.0)), 0.0, l.p.accent);
                    }
                }
                let title = l.caps(&self.tabs[i].title());
                let tcol = mix(l.p.dim, l.p.text, a.max(h));
                let clip = Rect::from_min_max(rect.min + vec2(16.0, 0.0), pos2(rect.right() - 30.0, rect.bottom()));
                text_at(ui, clip, pos2(rect.left() + 16.0, rect.center().y), Align2::LEFT_CENTER, &title, l.label(13.5), tcol);
                if n > 1 {
                    let cr = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(20.0, 20.0));
                    let cresp = ui.interact(cr, id.with("x"), Sense::click());
                    if resp.hovered() || active {
                        let ch = ui.ctx().animate_bool_with_time(id.with("xh"), cresp.hovered(), 0.1);
                        ui.painter().circle_filled(cr.center(), 9.0, l.p.top.gamma_multiply(ch));
                        icons::glyph(ui.painter(), cr.center(), Ico::Close, mix(l.p.dim, l.p.text, ch), 16.0);
                    }
                    if cresp.clicked() {
                        self.acts.push(Act::CloseTab(i));
                        continue;
                    }
                }
                if resp.clicked() {
                    self.acts.push(Act::SwitchTab(i));
                }
                if resp.middle_clicked() {
                    self.acts.push(Act::CloseTab(i));
                }
            }
            if icon_btn(ui, l, Ico::Plus, true, false, "New tab (Ctrl+T)").clicked() {
                self.acts.push(Act::AddTab);
            }
        });
    }

    fn ui_toolbar(&mut self, ui: &mut Ui, l: &Look) {
        let (can_back, can_fwd, can_up) = {
            let t = self.t();
            (!t.back.is_empty(), !t.fwd.is_empty(), t.path.parent().is_some())
        };
        let total = ui.available_width();
        let addr_w = (total - 484.0).max(160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if icon_btn(ui, l, Ico::Back, can_back, false, "Back (Alt+←)").clicked() {
                self.acts.push(Act::Back);
            }
            if icon_btn(ui, l, Ico::Forward, can_fwd, false, "Forward (Alt+→)").clicked() {
                self.acts.push(Act::Forward);
            }
            if icon_btn(ui, l, Ico::Up, can_up, false, "Up (Backspace)").clicked() {
                self.acts.push(Act::Up);
            }
            if icon_btn(ui, l, Ico::Refresh, true, false, "Refresh (F5)").clicked() {
                self.acts.push(Act::Refresh);
            }
            ui.add_space(6.0);
            self.ui_addr(ui, l, addr_w);
            ui.add_space(6.0);

            // search
            let (rect, _) = ui.allocate_exact_size(vec2(200.0, 36.0), Sense::hover());
            let a = self.active;
            let sid = Id::new("search_box");
            let focused = ui.memory(|m| m.has_focus(sid));
            let ring = ui.ctx().animate_bool_with_time(sid.with("r"), focused, 0.15);
            paint_field(ui, rect, l, ring);
            icons::glyph(ui.painter(), rect.left_center() + vec2(16.0, 0.0), Ico::Search, l.p.dim, 15.0);
            let inner = Rect::from_min_max(rect.min + vec2(32.0, 0.0), rect.max - vec2(8.0, 0.0));
            let r = ui.put(
                inner,
                egui::TextEdit::singleline(&mut self.tabs[a].filter)
                    .id(sid)
                    .frame(false)
                    .hint_text(egui::RichText::new("Search").color(l.p.dim))
                    .font(l.font(14.0))
                    .vertical_align(Align::Center)
                    .desired_width(inner.width()),
            );
            if r.changed() {
                self.tabs[a].dirty = true;
            }
            if self.focus_search {
                r.request_focus();
                self.focus_search = false;
            }

            let view_ico = if self.view == View::List { Ico::Grid } else { Ico::List };
            if icon_btn(ui, l, view_ico, true, false, "Toggle view").clicked() {
                self.view = if self.view == View::List { View::Grid } else { View::List };
            }
            let eye = if self.hidden { Ico::Eye } else { Ico::EyeOff };
            if icon_btn(ui, l, eye, true, self.hidden, "Hidden files (Ctrl+H)").clicked() {
                self.hidden = !self.hidden;
                self.rebuild_all();
            }
            let sort_resp = icon_btn(ui, l, Ico::Sort, true, false, "Sort");
            let mut changed = false;
            egui::popup::popup_below_widget(
                ui,
                Id::new("sort_popup"),
                &sort_resp,
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    ui.set_min_width(150.0);
                    for k in SortKey::ALL {
                        let mark = if k == self.sort { "●  " } else { "     " };
                        if ui.button(format!("{mark}{}", k.name())).clicked() {
                            if self.sort == k {
                                self.asc = !self.asc;
                            } else {
                                self.sort = k;
                                self.asc = true;
                            }
                            changed = true;
                        }
                    }
                    ui.separator();
                    if ui.button(if self.asc { "Ascending ↑" } else { "Descending ↓" }).clicked() {
                        self.asc = !self.asc;
                        changed = true;
                    }
                },
            );
            if sort_resp.clicked() {
                ui.memory_mut(|m| m.toggle_popup(Id::new("sort_popup")));
            }
            if changed {
                self.rebuild_all();
            }
        });
    }

    fn ui_addr(&mut self, ui: &mut Ui, l: &Look, width: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let editing = self.addr.is_some();
        let ring = ui.ctx().animate_bool_with_time(Id::new("addr_ring"), editing, 0.15);
        paint_field(ui, rect, l, ring);
        let inner = rect.shrink2(vec2(8.0, 0.0));
        if editing {
            self.addr_edit(ui, l, inner, rect);
        } else {
            self.addr_crumbs(ui, l, inner, rect);
        }
    }

    fn addr_crumbs(&mut self, ui: &mut Ui, l: &Look, inner: Rect, rect: Rect) {
        let path = self.t().path.clone();
        let home = fsx::home();
        let mut segs: Vec<(String, PathBuf)> = vec![];
        let (mut acc, rest) = if path.starts_with(&home) {
            segs.push(("Home".into(), home.clone()));
            (home.clone(), path.strip_prefix(&home).unwrap().to_path_buf())
        } else {
            segs.push(("/".into(), PathBuf::from("/")));
            (PathBuf::from("/"), path.strip_prefix("/").unwrap_or(&path).to_path_buf())
        };
        for c in rest.components() {
            acc.push(c.as_os_str());
            segs.push((c.as_os_str().to_string_lossy().into_owned(), acc.clone()));
        }
        let font = l.font(14.0);
        let widths: Vec<f32> =
            segs.iter().map(|(n, _)| ui.painter().layout_no_wrap(n.clone(), font.clone(), Color32::WHITE).size().x + 18.0 + 14.0).collect();
        let avail = inner.width() - 40.0;
        let mut start = segs.len();
        let mut used = 0.0;
        for i in (0..segs.len()).rev() {
            if used + widths[i] > avail && start < segs.len() {
                break;
            }
            used += widths[i];
            start = i;
        }
        let mut x = inner.left();
        if start > 0 {
            let r = Rect::from_min_size(pos2(x, rect.top() + 5.0), vec2(26.0, 26.0));
            let resp = ui.interact(r, Id::new("crumb_more"), Sense::click());
            text_at(ui, r, r.center(), Align2::CENTER_CENTER, "…", l.font(14.0), l.p.dim);
            if resp.clicked() {
                self.acts.push(Act::Go(segs[start - 1].1.clone()));
            }
            x += 28.0;
        }
        for i in start..segs.len() {
            let w = widths[i] - 14.0;
            let r = Rect::from_min_size(pos2(x, rect.top() + 5.0), vec2(w, 26.0));
            let id = Id::new(("crumb", i));
            let resp = ui.interact(r, id, Sense::click());
            let h = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.1);
            let last = i + 1 == segs.len();
            if h > 0.01 {
                ui.painter().rect_filled(r, l.cr(), l.p.top.gamma_multiply(h));
            }
            let col = if last { l.p.text } else { mix(l.p.dim, l.p.text, h) };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, &segs[i].0, font.clone(), col);
            if resp.clicked() {
                self.acts.push(Act::Go(segs[i].1.clone()));
            }
            if resp.middle_clicked() {
                self.acts.push(Act::NewTab(segs[i].1.clone()));
            }
            x += w;
            if !last {
                icons::glyph(ui.painter(), pos2(x + 3.0, rect.center().y), Ico::Chevron, l.p.dim, 16.0);
                x += 14.0;
            }
        }
        let rest = Rect::from_min_max(pos2(x, rect.top()), rect.right_bottom());
        if rest.width() > 4.0 {
            let resp = ui.interact(rest, Id::new("addr_rest"), Sense::click());
            if resp.clicked() {
                self.addr = Some(AddrEdit { buf: path.to_string_lossy().into_owned(), first: true, sugg: vec![], sugg_for: "\0".into(), sel: 0, nav: false });
            }
        }
    }

    fn addr_edit(&mut self, ui: &mut Ui, l: &Look, inner: Rect, outer: Rect) {
        let ctx = ui.ctx().clone();
        let mut ed = self.addr.take().unwrap();
        let id = Id::new("addr_text");
        let tab = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
        let down = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
        let up = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
        if !ed.sugg.is_empty() {
            if down {
                ed.sel = (ed.sel + 1) % ed.sugg.len();
                ed.nav = true;
            }
            if up {
                ed.sel = (ed.sel + ed.sugg.len() - 1) % ed.sugg.len();
                ed.nav = true;
            }
        }
        let resp = ui.put(
            inner,
            egui::TextEdit::singleline(&mut ed.buf).id(id).frame(false).font(l.font(14.0)).vertical_align(Align::Center).desired_width(inner.width()),
        );
        if ed.first {
            resp.request_focus();
            select_range(&ctx, id, 0, ed.buf.chars().count());
            ed.first = false;
        }
        if resp.changed() {
            ed.sel = 0;
            ed.nav = false;
        }
        let base = self.t().path.clone();
        if ed.sugg_for != ed.buf {
            ed.sugg = completions(&base, &ed.buf);
            ed.sugg_for = ed.buf.clone();
            ed.sel = ed.sel.min(ed.sugg.len().saturating_sub(1));
        }
        if tab {
            if let Some(s) = ed.sugg.get(ed.sel) {
                ed.buf = format!("{}/", s.display());
                let n = ed.buf.chars().count();
                select_range(&ctx, id, n, n);
            }
        }
        let enter = resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
        let mut go: Option<PathBuf> = None;
        if enter {
            go = Some(if ed.nav { ed.sugg[ed.sel].clone() } else { resolve(&base, &ed.buf) });
        }

        // suggestions popup
        let mut over_popup = false;
        if resp.has_focus() && !ed.sugg.is_empty() {
            let pos = outer.left_bottom() + vec2(0.0, 4.0);
            let area = egui::Area::new(Id::new("addr_sugg")).order(egui::Order::Foreground).fixed_pos(pos).show(&ctx, |ui| {
                Frame::popup(ui.style()).corner_radius(l.cr()).inner_margin(Margin::same(4)).show(ui, |ui| {
                    ui.set_width(outer.width() - 10.0);
                    for (i, s) in ed.sugg.iter().enumerate() {
                        let (r, rs) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                        let on = i == ed.sel;
                        if on || rs.hovered() {
                            ui.painter().rect_filled(r, l.cr(), mix(l.p.surface, l.p.accent, if on { 0.22 } else { 0.1 }));
                        }
                        let name = s.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        ui.painter().text(r.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, name, l.font(14.0), l.p.text);
                        if rs.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                            go = Some(s.clone());
                        }
                    }
                });
            });
            self.sugg_rect = area.response.rect;
            over_popup = ctx.input(|i| i.pointer.hover_pos()).map(|p| self.sugg_rect.contains(p)).unwrap_or(false);
        }
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        if let Some(p) = go {
            self.acts.push(Act::Go(p));
        } else if !esc && !(resp.lost_focus() && !over_popup) {
            self.addr = Some(ed);
        }
    }

    fn ui_status(&mut self, ui: &mut Ui, l: &Look) {
        let t = self.t();
        let n = t.vis.len();
        let mut s = format!("{n} item{}", if n == 1 { "" } else { "s" });
        if !t.sel.is_empty() {
            let size: u64 = t.entries.iter().filter(|e| t.sel.contains(&e.path)).map(|e| e.size).sum();
            s += &format!("  ·  {} selected", t.sel.len());
            if size > 0 {
                s += &format!(" ({})", fsx::fmt_size(size));
            }
        }
        let free = fsx::disk_usage(&t.path).map(|(_, f)| format!("{} free", fsx::fmt_size(f)));
        let rect = ui.max_rect();
        let p = ui.painter();
        p.text(pos2(rect.left() + 14.0, rect.center().y), Align2::LEFT_CENTER, l.caps(&s), l.label(12.5), l.p.dim);
        if let Some(f) = free {
            p.text(pos2(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, l.caps(&f), l.label(12.5), l.p.dim);
        }
        if let Some((paths, cut)) = &self.clip {
            let txt = format!("{} {} in clipboard", paths.len(), if *cut { "cut" } else { "copied" });
            p.text(pos2(rect.center().x + 140.0, rect.center().y), Align2::LEFT_CENTER, l.caps(&txt), l.label(12.5), l.p.accent);
        }
        if let Some(j) = self.jobs.first() {
            let w = 220.0;
            let bar = Rect::from_center_size(pos2(rect.center().x - 40.0, rect.center().y), vec2(w, 4.0));
            let pr = ui.ctx().animate_value_with_time(Id::new("job_pr"), j.progress(), 0.15);
            let r = if l.design == Design::Linear { 0 } else { 2 };
            p.rect_filled(bar, r, l.p.outline);
            p.rect_filled(Rect::from_min_size(bar.min, vec2(w * pr, 4.0)), r, l.p.accent);
            p.text(bar.left_top() + vec2(0.0, -8.0), Align2::LEFT_BOTTOM, l.caps(&j.label), l.label(11.5), l.p.dim);
        }
    }

    // --------------------------------------------------------------- files

    fn ui_files(&mut self, ui: &mut Ui, l: &Look) {
        let now = ui.ctx().input(|i| i.time);
        let a = self.active;
        if self.view == View::List {
            self.list_header(ui, l);
        }
        let area = ui.available_rect_before_wrap();
        let bg = ui.interact(area, Id::new("files_bg"), Sense::click());
        if bg.clicked() {
            let t = self.tm();
            t.sel.clear();
            t.cursor = None;
        }
        bg.context_menu(|ui| self.bg_menu(ui));

        let n = self.tabs[a].vis.len();
        if n == 0 {
            let t = &self.tabs[a];
            let (msg, col) = if t.loading.is_some() && t.entries.is_empty() {
                let dots = ((now * 3.0) as usize) % 4;
                (format!("Loading{}", ".".repeat(dots)), l.p.dim)
            } else if let Some(e) = &t.error {
                (e.clone(), l.p.danger)
            } else if !t.filter.is_empty() {
                ("No matches".to_owned(), l.p.dim)
            } else {
                ("This folder is empty".to_owned(), l.p.dim)
            };
            ui.painter().text(area.center(), Align2::CENTER_CENTER, msg, l.font(15.0), col);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            return;
        }
        if now - self.tabs[a].loaded_at < 0.8 {
            ui.ctx().request_repaint();
        }

        let want = self.tabs[a].want_scroll.take();
        let mut sa = egui::ScrollArea::vertical().id_salt(("files", a, self.tabs[a].path.clone())).auto_shrink([false, false]);
        if let Some(y) = want {
            sa = sa.vertical_scroll_offset(y.max(0.0));
        }
        let out = if self.view == View::List {
            let c = cols(area);
            sa.show_rows(ui, l.s.row_h, n, |ui, range| {
                for pos in range {
                    self.row_list(ui, l, pos, now, &c);
                }
            })
        } else {
            let cell_w = 128.0;
            let cell_h = 124.0;
            let cols_n = ((area.width() - 8.0) / cell_w).floor().max(1.0) as usize;
            self.grid_cols = cols_n;
            let rows = n.div_ceil(cols_n);
            sa.show_rows(ui, cell_h, rows, |ui, range| {
                for r in range {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), cell_h), Sense::hover());
                    let cw = row.width() / cols_n as f32;
                    for c in 0..cols_n {
                        let pos = r * cols_n + c;
                        if pos >= n {
                            break;
                        }
                        let cell = Rect::from_min_size(row.min + vec2(c as f32 * cw, 0.0), vec2(cw, cell_h)).shrink(3.0);
                        self.cell_grid(ui, l, pos, cell, now);
                    }
                }
            })
        };
        let t = &mut self.tabs[a];
        t.off = out.state.offset.y;
        t.view_h = out.inner_rect.height();
    }

    fn list_header(&mut self, ui: &mut Ui, l: &Look) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        let c = cols(rect);
        let mut zones: Vec<(SortKey, Rect, Align2, Pos2)> = vec![(
            SortKey::Name,
            Rect::from_min_max(rect.min, pos2(c.name_max, rect.bottom())),
            Align2::LEFT_CENTER,
            pos2(rect.left() + 48.0, rect.center().y),
        )];
        if let Some(x) = c.size_r {
            zones.push((SortKey::Size, Rect::from_min_max(pos2(x - 84.0, rect.top()), pos2(x + 4.0, rect.bottom())), Align2::RIGHT_CENTER, pos2(x, rect.center().y)));
        }
        if let Some(x) = c.mod_l {
            zones.push((SortKey::Modified, Rect::from_min_size(pos2(x, rect.top()), vec2(140.0, 30.0)), Align2::LEFT_CENTER, pos2(x, rect.center().y)));
        }
        if let Some(x) = c.type_l {
            zones.push((SortKey::Kind, Rect::from_min_size(pos2(x, rect.top()), vec2(96.0, 30.0)), Align2::LEFT_CENTER, pos2(x, rect.center().y)));
        }
        let mut changed = false;
        for (k, zr, al, tp) in zones {
            let resp = ui.interact(zr, Id::new(("hdr", k.name())), Sense::click());
            let on = self.sort == k;
            let col = mix(l.p.dim, l.p.text, if resp.hovered() || on { 1.0 } else { 0.0 });
            let mut label = l.caps(k.name());
            if on {
                label += if self.asc { " ↑" } else { " ↓" };
            }
            ui.painter().text(tp, al, label, l.label(12.5), col);
            if resp.clicked() {
                if on {
                    self.asc = !self.asc;
                } else {
                    self.sort = k;
                    self.asc = true;
                }
                changed = true;
            }
        }
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, l.p.outline.gamma_multiply(0.6)));
        if changed {
            self.rebuild_all();
        }
    }

    fn row_list(&mut self, ui: &mut Ui, l: &Look, pos: usize, now: f64, c: &Cols) {
        let a = self.active;
        let e = self.tabs[a].at(pos).clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), l.s.row_h), Sense::hover());
        let id = ui.id().with(("row", &e.path));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        let selected = self.tabs[a].sel.contains(&e.path);
        let hov = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
        let sel = ui.ctx().animate_bool_with_time(id.with("s"), selected, 0.14);
        let alpha = self.fade(now, a, pos.min(26) as f32 * 0.014, 0.2);
        if alpha <= 0.0 {
            return;
        }
        let shift = (1.0 - alpha) * 8.0;
        let rect_s = rect.translate(vec2(0.0, shift));
        paint_item_bg(ui, rect_s, l, hov, sel, alpha);

        let ih = (l.s.row_h - 12.0).clamp(18.0, 26.0);
        let icon = Rect::from_center_size(pos2(rect_s.left() + 28.0, rect_s.center().y), vec2(ih, ih));
        icons::entry_icon(ui.painter(), icon, e.kind, &e.ext, l, alpha);
        let dim_hidden = if e.hidden { 0.6 } else { 1.0 };
        let tc = l.p.text.gamma_multiply(alpha * dim_hidden);
        let dc = l.p.dim.gamma_multiply(alpha);
        let name_x = rect_s.left() + 48.0;
        let clip = Rect::from_min_max(rect_s.min, pos2(c.name_max, rect_s.bottom()));

        let renaming = self.rename.as_ref().map(|r| r.0 == e.path).unwrap_or(false);
        if renaming {
            let mut rn = self.rename.take().unwrap();
            let te = Rect::from_min_max(pos2(name_x - 6.0, rect.top() + 3.0), pos2(c.name_max, rect.bottom() - 3.0));
            let tid = Id::new("rename_edit");
            let r = ui.put(te, egui::TextEdit::singleline(&mut rn.1).id(tid).font(l.font(14.0)).vertical_align(Align::Center).desired_width(te.width()));
            if rn.2 {
                r.request_focus();
                let stem = Path::new(&rn.1).file_stem().map(|s| s.to_string_lossy().chars().count()).unwrap_or(0);
                select_range(ui.ctx(), tid, 0, if e.is_dir { rn.1.chars().count() } else { stem });
                rn.2 = false;
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let esc = ui.input(|i| i.key_pressed(Key::Escape));
            if r.lost_focus() && !esc {
                let _ = enter;
                self.do_rename(ui.ctx(), rn.0.clone(), rn.1.clone());
            } else if !r.lost_focus() {
                self.rename = Some(rn);
            }
        } else {
            let label = if e.is_link { format!("{}  ⇢", e.name) } else { e.name.clone() };
            text_at(ui, clip, pos2(name_x, rect_s.center().y), Align2::LEFT_CENTER, &label, l.font(14.0), tc);
        }
        let sf = l.label(12.5);
        if let Some(x) = c.size_r {
            if !e.is_dir {
                text_at(ui, rect_s, pos2(x, rect_s.center().y), Align2::RIGHT_CENTER, &fsx::fmt_size(e.size), sf.clone(), dc);
            }
        }
        if let (Some(x), Some(t)) = (c.mod_l, e.modified) {
            text_at(ui, rect_s, pos2(x, rect_s.center().y), Align2::LEFT_CENTER, &fsx::fmt_time(t), sf.clone(), dc);
        }
        if let Some(x) = c.type_l {
            let k = if e.is_dir || e.ext.is_empty() { e.kind.name().to_owned() } else { e.ext.to_uppercase() };
            text_at(ui, rect_s, pos2(x, rect_s.center().y), Align2::LEFT_CENTER, &l.caps(&k), sf, dc);
        }
        self.entry_interact(ui, &resp, pos, &e, selected);
    }

    fn cell_grid(&mut self, ui: &mut Ui, l: &Look, pos: usize, cell: Rect, now: f64) {
        let a = self.active;
        let e = self.tabs[a].at(pos).clone();
        let id = ui.id().with(("cell", &e.path));
        let resp = ui.interact(cell, id, Sense::click_and_drag());
        let selected = self.tabs[a].sel.contains(&e.path);
        let hov = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
        let sel = ui.ctx().animate_bool_with_time(id.with("s"), selected, 0.14);
        let alpha = self.fade(now, a, (pos % 40) as f32 * 0.012, 0.22);
        if alpha <= 0.0 {
            return;
        }
        let cell_s = cell.translate(vec2(0.0, (1.0 - alpha) * 10.0));
        let bgr = Rect::from_min_max(cell_s.min, cell_s.max);
        let p = ui.painter();
        match l.design {
            Design::Material => {
                let c = mix(mix(l.p.bg, l.p.hi, hov), l.p.accent, 0.24 * sel);
                p.rect_filled(bgr, l.card(), c.gamma_multiply(alpha));
            }
            Design::Nothing => {
                p.rect_filled(bgr, l.card(), mix(l.p.bg, l.p.hi, hov.max(sel)));
                if sel > 0.01 {
                    p.rect_stroke(bgr, l.card(), Stroke::new(1.0, l.p.text.gamma_multiply(0.5)), StrokeKind::Inside);
                    p.circle_filled(bgr.right_top() + vec2(-10.0, 10.0), 3.0 * sel, l.p.accent);
                }
            }
            Design::Linear => {
                p.rect_filled(bgr, l.card(), mix(mix(l.p.bg, l.p.hi, hov), l.p.accent, 0.13 * sel));
                p.rect_stroke(bgr, l.card(), Stroke::new(1.0, mix(l.p.outline, l.p.accent, sel)), StrokeKind::Inside);
            }
        }
        let isz = 62.0;
        let ir = Rect::from_center_size(pos2(cell_s.center().x, cell_s.top() + 14.0 + isz / 2.0), vec2(isz, isz));
        let mut drawn = false;
        if e.kind == Kind::Image && self.cfg.thumbnails {
            let tex = self.thumbs.get(&e.path).map(|t| (t.id(), t.size_vec2()));
            if let Some((tid, sz)) = tex {
                let sc = (isz / sz.x).min(isz / sz.y);
                let r = Rect::from_center_size(ir.center(), sz * sc);
                egui::Image::from_texture((tid, sz)).corner_radius(l.cr()).tint(Color32::WHITE.gamma_multiply(alpha)).paint_at(ui, r);
                drawn = true;
            }
        }
        if !drawn {
            icons::entry_icon(ui.painter(), ir, e.kind, &e.ext, l, alpha);
        }
        let renaming = self.rename.as_ref().map(|r| r.0 == e.path).unwrap_or(false);
        let ty = ir.bottom() + 8.0;
        if renaming {
            let mut rn = self.rename.take().unwrap();
            let te = Rect::from_min_max(pos2(cell_s.left() + 4.0, ty - 2.0), pos2(cell_s.right() - 4.0, ty + 22.0));
            let tid = Id::new("rename_edit");
            let r = ui.put(te, egui::TextEdit::singleline(&mut rn.1).id(tid).font(l.font(13.0)).desired_width(te.width()));
            if rn.2 {
                r.request_focus();
                select_range(ui.ctx(), tid, 0, rn.1.chars().count());
                rn.2 = false;
            }
            let esc = ui.input(|i| i.key_pressed(Key::Escape));
            if r.lost_focus() && !esc {
                self.do_rename(ui.ctx(), rn.0.clone(), rn.1.clone());
            } else if !r.lost_focus() {
                self.rename = Some(rn);
            }
        } else {
            let col = l.p.text.gamma_multiply(alpha * if e.hidden { 0.6 } else { 1.0 });
            let mut job = LayoutJob::simple(e.name.clone(), l.font(13.0), col, cell_s.width() - 12.0);
            job.wrap.max_rows = 2;
            job.wrap.break_anywhere = true;
            job.halign = Align::Center;
            let g = ui.painter().layout_job(job);
            let gp = pos2(cell_s.center().x, ty);
            ui.painter().with_clip_rect(cell_s).galley(gp, g, col);
        }
        self.entry_interact(ui, &resp, pos, &e, selected);
    }

    fn entry_interact(&mut self, ui: &mut Ui, resp: &Response, pos: usize, e: &Entry, selected: bool) {
        if resp.clicked() {
            let m = ui.input(|i| i.modifiers);
            if self.cfg.single_click && !m.command && !m.shift {
                self.select_only(pos);
                self.acts.push(Act::Open(e.path.clone()));
            } else {
                self.click_select(pos, m);
            }
        }
        if resp.double_clicked() && !self.cfg.single_click {
            self.acts.push(Act::Open(e.path.clone()));
        }
        if resp.middle_clicked() && e.is_dir {
            self.acts.push(Act::NewTab(e.path.clone()));
        }
        if resp.secondary_clicked() && !selected {
            self.select_only(pos);
        }
        resp.context_menu(|ui| self.entry_menu(ui, e));
    }

    fn entry_menu(&mut self, ui: &mut Ui, e: &Entry) {
        ui.set_min_width(190.0);
        let act = |ui: &mut Ui, label: &str, a: Act, acts: &mut Vec<Act>| {
            if ui.button(label).clicked() {
                acts.push(a);
                ui.close_menu();
            }
        };
        let mut v: Vec<Act> = vec![];
        act(ui, "Open", Act::Open(e.path.clone()), &mut v);
        if e.is_dir {
            act(ui, "Open in new tab", Act::NewTab(e.path.clone()), &mut v);
        }
        ui.separator();
        act(ui, "Cut", Act::Cut, &mut v);
        act(ui, "Copy", Act::Copy, &mut v);
        if e.is_dir && self.clip.is_some() {
            act(ui, "Paste into folder", Act::Paste(Some(e.path.clone())), &mut v);
        }
        ui.separator();
        act(ui, "Rename", Act::Rename(e.path.clone()), &mut v);
        act(ui, "Move to trash", Act::Trash, &mut v);
        act(ui, "Delete permanently", Act::DeleteAsk, &mut v);
        ui.separator();
        act(ui, "Copy path", Act::CopyPath, &mut v);
        act(ui, "Properties", Act::Props, &mut v);
        self.acts.extend(v);
    }

    fn bg_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(190.0);
        let mut v: Vec<Act> = vec![];
        let item = |ui: &mut Ui, label: &str, a: Act, en: bool, v: &mut Vec<Act>| {
            if ui.add_enabled(en, egui::Button::new(label)).clicked() {
                v.push(a);
                ui.close_menu();
            }
        };
        item(ui, "New folder", Act::NewFolder, true, &mut v);
        item(ui, "New file", Act::NewFile, true, &mut v);
        ui.separator();
        item(ui, "Paste", Act::Paste(None), self.clip.is_some(), &mut v);
        item(ui, "Select all", Act::SelectAll, true, &mut v);
        item(ui, "Refresh", Act::Refresh, true, &mut v);
        if self.t().path.starts_with(fsx::trash_base()) {
            ui.separator();
            item(ui, "Empty trash", Act::EmptyTrash, true, &mut v);
        }
        ui.separator();
        item(ui, "Open in new tab", Act::NewTab(self.t().path.clone()), true, &mut v);
        item(ui, "Properties", Act::Props, true, &mut v);
        self.acts.extend(v);
    }

    // ------------------------------------------------------------ overlays

    fn ui_overlays(&mut self, ctx: &Context, l: &Look) {
        // dialogs
        if let Some(d) = self.dialog.take() {
            let mut keep = true;
            let mut run: Option<Vec<PathBuf>> = None;
            let modal = egui::Modal::new(Id::new("dialog")).frame(Frame::popup(&ctx.style()).corner_radius(l.card()).inner_margin(Margin::same(18))).show(ctx, |ui| {
                ui.set_width(360.0);
                match &d {
                    Dialog::Confirm { title, paths } => {
                        ui.label(egui::RichText::new(title).font(l.font(16.0)).color(l.p.text));
                        ui.add_space(6.0);
                        for p in paths.iter().take(5) {
                            ui.label(egui::RichText::new(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).color(l.p.dim));
                        }
                        if paths.len() > 5 {
                            ui.label(egui::RichText::new(format!("… and {} more", paths.len() - 5)).color(l.p.dim));
                        }
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("This cannot be undone.").color(l.p.danger));
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button(egui::RichText::new("Delete").color(l.p.danger)).clicked() {
                                run = Some(paths.clone());
                                keep = false;
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    }
                    Dialog::Props(paths) => {
                        let p = &paths[0];
                        ui.label(egui::RichText::new(if paths.len() > 1 { format!("{} items", paths.len()) } else { p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into()) }).font(l.font(17.0)));
                        ui.add_space(8.0);
                        let md = std::fs::metadata(p).ok();
                        egui::Grid::new("props").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                            let mut row = |k: &str, v: String| {
                                ui.label(egui::RichText::new(k).color(l.p.dim));
                                ui.label(v);
                                ui.end_row();
                            };
                            row("Location", p.parent().map(|x| x.display().to_string()).unwrap_or_default());
                            if paths.len() > 1 {
                                let total: u64 = paths.iter().filter_map(|p| std::fs::metadata(p).ok()).filter(|m| m.is_file()).map(|m| m.len()).sum();
                                row("Total size", fsx::fmt_size(total));
                            } else if let Some(m) = &md {
                                row("Type", if m.is_dir() { "Folder".into() } else { p.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_else(|| "File".into()) });
                                if m.is_file() {
                                    row("Size", format!("{} ({} bytes)", fsx::fmt_size(m.len()), m.len()));
                                }
                                if let Ok(t) = m.modified() {
                                    row("Modified", fsx::fmt_time(t));
                                }
                                if let Some(mode) = fsx::mode_of(p) {
                                    row("Permissions", format!("{}  ({:o})", fsx::fmt_perms(mode), mode));
                                }
                            }
                        });
                        ui.add_space(10.0);
                        if ui.button("Close").clicked() {
                            keep = false;
                        }
                    }
                }
            });
            if modal.should_close() {
                keep = false;
            }
            if let Some(paths) = run {
                self.jobs.push(fsx::spawn_job(Op::Delete, paths, None, ctx.clone()));
            }
            if keep {
                self.dialog = Some(d);
            }
        }

        // toasts
        let now = ctx.input(|i| i.time);
        for (i, (msg, born, err)) in self.toasts.iter().enumerate() {
            let age = (now - born) as f32;
            let a = (age / 0.18).min(1.0).min(((3.2 - age) / 0.3).clamp(0.0, 1.0));
            let slide = (1.0 - (age / 0.25).min(1.0)) * 24.0;
            egui::Area::new(Id::new(("toast", i))).order(egui::Order::Tooltip).anchor(Align2::RIGHT_BOTTOM, vec2(-18.0 + slide, -46.0 - i as f32 * 46.0)).show(ctx, |ui| {
                ui.set_opacity(a);
                let accent = if *err { l.p.danger } else { l.p.accent };
                Frame::new()
                    .fill(l.p.hi)
                    .stroke(Stroke::new(1.0, mix(l.p.outline, accent, 0.6)))
                    .corner_radius(l.cr())
                    .inner_margin(Margin::symmetric(14, 10))
                    .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if l.design == Design::Linear { 0 } else { 80 }) })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 4.0, accent);
                            ui.label(egui::RichText::new(msg).font(l.font(13.5)).color(l.p.text));
                        });
                    });
            });
        }
    }
}

fn paint_field(ui: &Ui, rect: Rect, l: &Look, ring: f32) {
    let p = ui.painter();
    match l.design {
        Design::Material => {
            p.rect_filled(rect, l.cr(), l.p.surface);
            if ring > 0.01 {
                p.rect_stroke(rect, l.cr(), Stroke::new(1.5, l.p.accent.gamma_multiply(ring)), StrokeKind::Inside);
            }
        }
        Design::Nothing | Design::Linear => {
            p.rect_filled(rect, l.cr(), l.p.bg);
            p.rect_stroke(rect, l.cr(), Stroke::new(1.0, mix(l.p.outline, l.p.accent, ring)), StrokeKind::Inside);
        }
    }
}

fn setup_fonts(ctx: &Context, ui_font: &str, mono_font: &str) {
    use egui::{FontData, FontDefinitions, FontFamily};
    use std::{process::Command, sync::Arc};
    let find = |names: &[&str]| -> Option<Vec<u8>> {
        for n in names.iter().filter(|n| !n.is_empty()) {
            let Ok(o) = Command::new("fc-match").args(["-f", "%{family}|%{file}", n]).output() else { return None };
            let s = String::from_utf8_lossy(&o.stdout).into_owned();
            if let Some((fam, file)) = s.split_once('|') {
                if fam.to_lowercase().contains(&n.to_lowercase()) {
                    if let Ok(b) = std::fs::read(file) {
                        return Some(b);
                    }
                }
            }
        }
        None
    };
    let mut fonts = FontDefinitions::default();
    if let Some(b) = find(&[ui_font, "Google Sans Flex", "Google Sans", "IBM Plex Sans", "Inter"]) {
        fonts.font_data.insert("ui".into(), Arc::new(FontData::from_owned(b)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "ui".into());
    }
    if let Some(b) = find(&[mono_font, "JetBrainsMono Nerd Font", "JetBrains Mono", "SF Mono"]) {
        fonts.font_data.insert("mono".into(), Arc::new(FontData::from_owned(b)));
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "mono".into());
    }
    ctx.set_fonts(fonts);
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _f: &mut eframe::Frame) {
        self.theme.tick(ctx);
        let l = self.theme.look();
        self.poll(ctx);
        self.handle_keys(ctx);
        let p = l.p;

        egui::SidePanel::left("side")
            .exact_width(228.0)
            .resizable(false)
            .frame(Frame::new().fill(p.surface).inner_margin(Margin::symmetric(10, 8)).stroke(Stroke::new(if l.design == Design::Material { 0.0 } else { 1.0 }, p.outline)))
            .show(ctx, |ui| self.ui_sidebar(ui, &l));
        egui::TopBottomPanel::top("tabs").exact_height(44.0).frame(Frame::new().fill(p.surface).inner_margin(Margin::symmetric(10, 6))).show(ctx, |ui| self.ui_tabs(ui, &l));
        egui::TopBottomPanel::top("toolbar").exact_height(54.0).frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(12, 9))).show(ctx, |ui| self.ui_toolbar(ui, &l));
        egui::TopBottomPanel::bottom("status").exact_height(32.0).frame(Frame::new().fill(p.surface)).show(ctx, |ui| self.ui_status(ui, &l));
        let side_frame = Frame::new().fill(p.surface).inner_margin(Margin::symmetric(16, 12)).stroke(Stroke::new(1.0, p.outline));
        egui::SidePanel::right("settings").exact_width(352.0).resizable(false).frame(side_frame).show_animated(ctx, self.settings_open, |ui| self.ui_settings(ui, &l));
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(8, 0))).show(ctx, |ui| self.ui_files(ui, &l));

        self.ui_overlays(ctx, &l);
        self.run_acts(ctx);
        if self.cfg_changed {
            self.cfg_changed = false;
            self.apply_cfg(ctx);
        }
        self.sync_cfg();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.cfg.save();
    }
}
