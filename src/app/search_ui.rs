//! Advanced search panel: scope, subfolders, contents, match mode (words / exact /
//! wildcard / regex), case, type(s), extensions, date field + range, size range,
//! saved searches, and the `ext: size: modified: path: -word` operators.

use super::settings_ui::hint;
use super::*;
use crate::{
    config::Settings,
    search::{DateField, Match},
};
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Scope {
    Here,
    Home,
    Computer,
    Custom,
}

#[derive(Clone, PartialEq)]
pub(super) struct SearchOpts {
    pub scope: Scope,
    pub custom: String,
    pub recursive: bool,
    pub kinds: Vec<Kind>,
    pub exts: String,
    pub age: Age,
    pub field: DateField,
    pub from: String,
    pub to: String,
    pub min: String,
    pub max: String,
    pub mode: Match,
    pub case: bool,
    pub contents: bool,
    pub skip: bool,
}

impl Default for SearchOpts {
    fn default() -> Self {
        Self {
            scope: Scope::Here,
            custom: String::new(),
            recursive: true,
            kinds: vec![],
            exts: String::new(),
            age: Age::Any,
            field: DateField::Modified,
            from: String::new(),
            to: String::new(),
            min: String::new(),
            max: String::new(),
            mode: Match::Words,
            case: false,
            contents: false,
            skip: true,
        }
    }
}

const KINDS: [(&str, Kind); 8] = [
    ("Folders", Kind::Folder),
    ("Images", Kind::Image),
    ("Audio", Kind::Audio),
    ("Video", Kind::Video),
    ("Documents", Kind::Doc),
    ("PDF", Kind::Pdf),
    ("Archives", Kind::Archive),
    ("Code", Kind::Code),
];

fn kind_key(k: Kind) -> &'static str {
    KINDS.iter().find(|(_, x)| *x == k).map(|(n, _)| *n).unwrap_or("")
}

impl SearchOpts {
    fn to_json(&self) -> Value {
        json!({
            "scope": match self.scope { Scope::Here => "here", Scope::Home => "home", Scope::Computer => "computer", Scope::Custom => "custom" },
            "custom": self.custom,
            "recursive": self.recursive,
            "kinds": self.kinds.iter().map(|k| kind_key(*k)).collect::<Vec<_>>(),
            "exts": self.exts,
            "age": match self.age { Age::Any => "any", Age::Day => "day", Age::Week => "week", Age::Month => "month", Age::Year => "year" },
            "field": match self.field { DateField::Modified => "modified", DateField::Created => "created", DateField::Accessed => "accessed" },
            "from": self.from, "to": self.to, "min": self.min, "max": self.max,
            "mode": match self.mode { Match::Words => "words", Match::Exact => "exact", Match::Wildcard => "wildcard", Match::Regex => "regex" },
            "case": self.case, "contents": self.contents, "skip": self.skip,
        })
    }

    fn from_json(v: &Value) -> Self {
        let mut o = Self::default();
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let b = |k: &str, d: bool| v.get(k).and_then(|x| x.as_bool()).unwrap_or(d);
        o.scope = match s("scope").as_str() {
            "home" => Scope::Home,
            "computer" => Scope::Computer,
            "custom" => Scope::Custom,
            _ => Scope::Here,
        };
        o.custom = s("custom");
        o.recursive = b("recursive", true);
        if let Some(a) = v.get("kinds").and_then(|x| x.as_array()) {
            o.kinds = a.iter().filter_map(|x| x.as_str()).filter_map(|n| KINDS.iter().find(|(kn, _)| *kn == n).map(|(_, k)| *k)).collect();
        }
        o.exts = s("exts");
        o.age = match s("age").as_str() {
            "day" => Age::Day,
            "week" => Age::Week,
            "month" => Age::Month,
            "year" => Age::Year,
            _ => Age::Any,
        };
        o.field = match s("field").as_str() {
            "created" => DateField::Created,
            "accessed" => DateField::Accessed,
            _ => DateField::Modified,
        };
        (o.from, o.to, o.min, o.max) = (s("from"), s("to"), s("min"), s("max"));
        o.mode = match s("mode").as_str() {
            "exact" => Match::Exact,
            "wildcard" => Match::Wildcard,
            "regex" => Match::Regex,
            _ => Match::Words,
        };
        o.case = b("case", false);
        o.contents = b("contents", false);
        o.skip = b("skip", true);
        o
    }
}

#[derive(Clone)]
pub(super) struct Saved {
    pub name: String,
    pub query: String,
    pub opts: SearchOpts,
}

fn saved_path() -> PathBuf {
    Settings::dir().join("searches.json")
}

pub(super) fn load_saved() -> Vec<Saved> {
    let Some(v) = std::fs::read_to_string(saved_path()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        return vec![];
    };
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|o| {
                    Some(Saved { name: o.get("name")?.as_str()?.to_owned(), query: o.get("query")?.as_str()?.to_owned(), opts: SearchOpts::from_json(o.get("opts")?) })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save_saved(list: &[Saved]) -> Result<(), String> {
    let v: Vec<Value> = list.iter().map(|s| json!({"name": s.name, "query": s.query, "opts": s.opts.to_json()})).collect();
    let dir = Settings::dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    std::fs::write(saved_path(), serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| format!("cannot save {}: {e}", saved_path().display()))
}

fn mini_field(ui: &mut Ui, l: &Look, id: &str, buf: &mut String, hint_text: &str, w: f32, bad: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    let fid = Id::new(("mf", id));
    let focus = ui.memory(|m| m.has_focus(fid));
    let ring = ui.ctx().animate_bool_with_time(fid.with("r"), focus, 0.12);
    let rad = if l.design == Design::Linear { egui::CornerRadius::same(2) } else { egui::CornerRadius::same(14) };
    ui.painter().rect_filled(rect, rad, l.p.surface);
    let col = if bad { l.p.danger } else { mix(l.p.outline, l.p.accent, ring) };
    ui.painter().rect_stroke(rect, rad, Stroke::new(1.0, col), StrokeKind::Inside);
    ui.put(
        rect.shrink2(vec2(10.0, 0.0)),
        egui::TextEdit::singleline(buf)
            .id(fid)
            .frame(false)
            .hint_text(egui::RichText::new(hint_text).color(l.p.dim.gamma_multiply(0.7)))
            .font(l.font(13.0))
            .vertical_align(Align::Center)
            .desired_width(rect.width() - 20.0),
    )
}

const SIZES: [(&str, &str, &str); 6] = [("Any", "", ""), ("Empty", "", "0"), ("< 1 MB", "", "1mb"), ("1–100 MB", "1mb", "100mb"), ("> 100 MB", "100mb", ""), ("> 1 GB", "1gb", "")];

impl App {
    pub(super) fn build_query(&self, idx: usize) -> Result<search::Query, String> {
        let o = &self.so;
        let t = &self.tabs[idx];
        let root = match o.scope {
            Scope::Here => t.path.clone(),
            Scope::Home => fsx::home(),
            Scope::Computer => PathBuf::from("/"),
            Scope::Custom => {
                let p = resolve(&t.path, &o.custom);
                if !p.is_dir() {
                    return Err(format!("Folder not found: {}", p.display()));
                }
                p
            }
        };
        let mut q = search::Query::new(root);
        q.recursive = o.recursive;
        q.kinds = o.kinds.clone();
        q.exts = o.exts.split([',', ' ']).map(|e| e.trim().trim_start_matches('.').to_lowercase()).filter(|e| !e.is_empty()).collect();
        q.field = o.field;
        let date = |s: &str, end: bool, what: &str| -> Result<Option<std::time::SystemTime>, String> {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                search::parse_date(s, end).map(Some).ok_or(format!("Invalid “{what}” date, use YYYY-MM-DD"))
            }
        };
        q.from = date(&o.from, false, "from")?;
        q.to = date(&o.to, true, "to")?;
        q.within = if q.from.is_some() || q.to.is_some() { None } else { o.age.secs().map(std::time::Duration::from_secs) };
        let size = |s: &str, what: &str| -> Result<Option<u64>, String> {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                search::parse_size(s).map(Some).ok_or(format!("Invalid {what} size, e.g. 500kb or 2gb"))
            }
        };
        q.min_size = size(&o.min, "min")?;
        q.max_size = size(&o.max, "max")?;
        q.mode = o.mode;
        q.case = o.case;
        q.contents = o.contents;
        q.hidden = self.hidden;
        q.skip_dirs = o.skip;
        search::apply_operators(t.query.trim(), &mut q);
        Ok(q)
    }

    fn persist_saved(&mut self, ctx: &Context) {
        if let Err(e) = save_saved(&self.saved) {
            eprintln!("edots-fm: {e}");
            self.toast(ctx, e, true);
        }
    }

    pub(super) fn ui_searchbar(&mut self, ui: &mut Ui, l: &Look) {
        let a = self.active;
        let mut o = self.so.clone();
        let mut text_changed = false;
        let (mut save_now, mut apply, mut delete) = (false, None::<usize>, None::<usize>);
        let mut adv = self.adv_open;
        let saved_names: Vec<String> = self.saved.iter().map(|s| s.name.clone()).collect();

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            tag(ui, l, "Search in");
            for (sc, name) in [(Scope::Here, "This folder"), (Scope::Home, "Home"), (Scope::Computer, "Computer"), (Scope::Custom, "Custom…")] {
                if chip(ui, l, "scope", name, o.scope == sc) {
                    o.scope = sc;
                }
            }
            if o.scope == Scope::Custom {
                text_changed |= mini_field(ui, l, "custom", &mut o.custom, "/path/to/folder", 190.0, false).changed();
            }
            ui.add_space(8.0);
            if chip(ui, l, "rec", "Subfolders", o.recursive) {
                o.recursive = !o.recursive;
            }
            if chip(ui, l, "contents", "File contents", o.contents) {
                o.contents = !o.contents;
            }
            if chip(ui, l, "adv", "Advanced", adv) {
                adv = !adv;
            }
            if chip(ui, l, "reset", "Reset", false) {
                o = SearchOpts::default();
            }
            ui.end_row();

            tag(ui, l, "Type");
            if chip(ui, l, "kind", "Any", o.kinds.is_empty()) {
                o.kinds.clear();
            }
            for (name, k) in KINDS {
                let on = o.kinds.contains(&k);
                if chip(ui, l, "kind", name, on) {
                    if on {
                        o.kinds.retain(|x| *x != k);
                    } else {
                        o.kinds.push(k);
                    }
                }
            }
            ui.end_row();

            tag(ui, l, "Modified");
            for age in Age::ALL {
                if chip(ui, l, "age", age.name(), o.age == age) {
                    o.age = age;
                }
            }

            if adv {
                ui.end_row();
                tag(ui, l, "Match");
                for (m, name) in [(Match::Words, "Words"), (Match::Exact, "Exact phrase"), (Match::Wildcard, "Wildcard * ?"), (Match::Regex, "Regex")] {
                    if chip(ui, l, "mode", name, o.mode == m) {
                        o.mode = m;
                    }
                }
                ui.add_space(8.0);
                if chip(ui, l, "case", "Match case", o.case) {
                    o.case = !o.case;
                }
                if chip(ui, l, "skip", "Skip .git, node_modules, target", o.skip) {
                    o.skip = !o.skip;
                }
                ui.end_row();

                tag(ui, l, "Extensions");
                text_changed |= mini_field(ui, l, "exts", &mut o.exts, "png, jpg, rs", 170.0, false).changed();
                ui.end_row();

                tag(ui, l, "Date");
                for (f, name) in [(DateField::Modified, "Modified"), (DateField::Created, "Created"), (DateField::Accessed, "Accessed")] {
                    if chip(ui, l, "field", name, o.field == f) {
                        o.field = f;
                    }
                }
                tag(ui, l, "from");
                let bad = !o.from.trim().is_empty() && search::parse_date(&o.from, false).is_none();
                text_changed |= mini_field(ui, l, "from", &mut o.from, "YYYY-MM-DD", 112.0, bad).changed();
                tag(ui, l, "to");
                let bad = !o.to.trim().is_empty() && search::parse_date(&o.to, true).is_none();
                text_changed |= mini_field(ui, l, "to", &mut o.to, "YYYY-MM-DD", 112.0, bad).changed();
                ui.end_row();

                tag(ui, l, "Size");
                for (name, mn, mx) in SIZES {
                    if chip(ui, l, "size", name, o.min == mn && o.max == mx) {
                        o.min = mn.to_owned();
                        o.max = mx.to_owned();
                    }
                }
                tag(ui, l, "min");
                let bad = !o.min.trim().is_empty() && search::parse_size(&o.min).is_none();
                text_changed |= mini_field(ui, l, "min", &mut o.min, "1mb", 76.0, bad).changed();
                tag(ui, l, "max");
                let bad = !o.max.trim().is_empty() && search::parse_size(&o.max).is_none();
                text_changed |= mini_field(ui, l, "max", &mut o.max, "100mb", 76.0, bad).changed();
                ui.end_row();

                tag(ui, l, "Saved");
                for (i, name) in saved_names.iter().enumerate() {
                    let r = chip_r(ui, l, "saved", name, false);
                    if r.clicked() {
                        apply = Some(i);
                    }
                    r.context_menu(|ui| {
                        if ui.button("Delete saved search").clicked() {
                            delete = Some(i);
                            ui.close_menu();
                        }
                    });
                }
                if chip(ui, l, "savenow", "Save this search", false) {
                    save_now = true;
                }
            }
        });

        self.adv_open = adv;
        if let Some(i) = delete {
            self.saved.remove(i);
            self.persist_saved(&ui.ctx().clone());
        }
        if let Some(i) = apply {
            let s = self.saved[i].clone();
            o = s.opts;
            self.tabs[a].query = s.query;
            self.tabs[a].query_at = Some(0.0);
        }
        if save_now {
            let q = self.tabs[a].query.trim().to_owned();
            let name: String = if q.is_empty() { "Filter search".to_owned() } else { q.chars().take(26).collect() };
            let item = Saved { name: name.clone(), query: q, opts: o.clone() };
            match self.saved.iter_mut().find(|s| s.name == name) {
                Some(s) => *s = item,
                None => self.saved.push(item),
            }
            self.persist_saved(&ui.ctx().clone());
            self.toast(ui.ctx(), format!("Saved search “{name}”"), false);
        }
        if o != self.so {
            self.so = o;
            let now = ui.input(|i| i.time);
            self.tabs[a].query_at = Some(if text_changed { now } else { 0.0 });
        }
        if let Some(e) = self.search_err.clone() {
            hint(ui, l, &e, l.p.danger);
        } else if self.adv_open {
            hint(ui, l, "Operators in the search box:  ext:png,jpg   type:image   size:>5mb   size:1mb..10mb   modified:7d   path:docs   -skipword   \"exact phrase\"", l.p.dim);
        }
    }
}
