//! Settings panel (slides in from the right, Ctrl+,).

use super::*;
use crate::{
    config::{Mode, Source},
    theme::hex,
};

fn section(ui: &mut Ui, l: &Look, title: &str) {
    ui.add_space(16.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, l.caps(title), l.label(11.5), l.p.accent);
    ui.painter().hline(r.x_range(), r.bottom() + 2.0, Stroke::new(1.0, l.p.outline.gamma_multiply(0.7)));
    ui.add_space(8.0);
}

pub(super) fn caption(ui: &mut Ui, l: &Look, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let a = if ui.is_enabled() { 1.0 } else { 0.5 };
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, text, l.font(13.0), l.p.dim.gamma_multiply(a));
}

pub(super) fn hint(ui: &mut Ui, l: &Look, text: &str, col: Color32) {
    let g = ui.painter().layout(text.to_owned(), l.font(12.0), col, ui.available_width());
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, col);
}

fn segmented(ui: &mut Ui, l: &Look, id: &str, labels: &[&str], cur: usize) -> Option<usize> {
    let enabled = ui.is_enabled();
    let w = ui.available_width();
    let h = 34.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let n = labels.len() as f32;
    let sw = (w - 6.0) / n;
    let pos = ui.ctx().animate_value_with_time(Id::new(("seg", id)), cur as f32, 0.18);
    let p = ui.painter();
    p.rect_filled(rect, l.cr(), l.p.bg);
    if l.design != Design::Material {
        p.rect_stroke(rect, l.cr(), Stroke::new(1.0, l.p.outline), StrokeKind::Inside);
    }
    let pill = Rect::from_min_size(rect.min + vec2(3.0 + pos * sw, 3.0), vec2(sw, h - 6.0));
    match l.design {
        Design::Material => {
            p.rect_filled(pill, l.cr(), l.p.accent);
        }
        Design::Nothing => {
            p.rect_filled(pill, l.cr(), l.p.top);
            p.rect_stroke(pill, l.cr(), Stroke::new(1.0, l.p.text.gamma_multiply(0.5)), StrokeKind::Inside);
        }
        Design::Linear => {
            p.rect_filled(pill, l.cr(), mix(l.p.bg, l.p.accent, 0.16));
            p.rect_stroke(pill, l.cr(), Stroke::new(1.0, l.p.accent), StrokeKind::Inside);
        }
    }
    let mut out = None;
    for (i, lab) in labels.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(3.0 + i as f32 * sw, 3.0), vec2(sw, h - 6.0));
        let resp = ui.interact(r, Id::new(("segb", id, i)), Sense::click());
        let on = (pos - i as f32).abs().min(1.0);
        let on = 1.0 - on;
        let on_col = if l.design == Design::Material { l.p.on_accent } else { l.p.text };
        let col = mix(l.p.dim, on_col, on);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, l.caps(lab), l.label(13.0), col);
        if resp.clicked() && enabled && i != cur {
            out = Some(i);
        }
    }
    ui.add_space(2.0);
    out
}

pub(super) fn switch_row(ui: &mut Ui, l: &Look, id: &str, title: &str, sub: &str, v: &mut bool) {
    let enabled = ui.is_enabled();
    let h = if sub.is_empty() { 36.0 } else { 46.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let sid = Id::new(("sw", id));
    let sw = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(42.0, 24.0));
    let resp = ui.interact(rect, sid, Sense::click());
    let t = ui.ctx().animate_bool_with_time(sid.with("t"), *v, 0.16);
    let a = if enabled { 1.0 } else { 0.5 };
    let p = ui.painter();
    let ty = if sub.is_empty() { rect.center().y } else { rect.top() + 14.0 };
    p.text(pos2(rect.left(), ty), Align2::LEFT_CENTER, title, l.font(14.0), l.p.text.gamma_multiply(a));
    if !sub.is_empty() {
        p.text(pos2(rect.left(), rect.top() + 33.0), Align2::LEFT_CENTER, sub, l.font(12.0), l.p.dim.gamma_multiply(a));
    }
    let rad = if l.design == Design::Linear { 2 } else { 12 };
    p.rect_filled(sw, rad, mix(l.p.top, l.p.accent, t).gamma_multiply(a));
    if l.design != Design::Material {
        p.rect_stroke(sw, rad, Stroke::new(1.0, mix(l.p.outline, l.p.accent, t)), StrokeKind::Inside);
    }
    let kx = sw.left() + 12.0 + t * 18.0;
    let kc = if l.design == Design::Material { mix(l.p.dim, l.p.on_accent, t) } else { mix(l.p.dim, l.p.text, t) };
    if l.design == Design::Linear {
        p.rect_filled(Rect::from_center_size(pos2(kx, sw.center().y), vec2(14.0, 14.0)), 1, kc);
    } else {
        p.circle_filled(pos2(kx, sw.center().y), 8.0, kc);
    }
    if resp.clicked() && enabled {
        *v = !*v;
    }
}

pub(super) fn text_field(ui: &mut Ui, l: &Look, id: &str, buf: &mut String, hint_text: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let fid = Id::new(("tf", id));
    let focus = ui.memory(|m| m.has_focus(fid));
    let ring = ui.ctx().animate_bool_with_time(fid.with("r"), focus, 0.15);
    ui.painter().rect_filled(rect, l.cr(), l.p.bg);
    let stroke = if l.design == Design::Material { Stroke::new(1.5, l.p.accent.gamma_multiply(ring)) } else { Stroke::new(1.0, mix(l.p.outline, l.p.accent, ring)) };
    ui.painter().rect_stroke(rect, l.cr(), stroke, StrokeKind::Inside);
    ui.put(
        rect.shrink2(vec2(10.0, 0.0)),
        egui::TextEdit::singleline(buf).id(fid).frame(false).hint_text(egui::RichText::new(hint_text).color(l.p.dim.gamma_multiply(0.7))).font(l.font(13.5)).vertical_align(Align::Center).desired_width(rect.width() - 20.0),
    )
}

pub(super) fn button(ui: &mut Ui, l: &Look, label: &str, danger: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let col = if danger { l.p.danger } else { l.p.text };
    let p = ui.painter();
    p.rect_filled(rect, l.cr(), mix(l.p.hi, l.p.top, h));
    if l.design != Design::Material || h > 0.01 {
        p.rect_stroke(rect, l.cr(), Stroke::new(1.0, mix(l.p.outline, col, h)), StrokeKind::Inside);
    }
    p.text(rect.center(), Align2::CENTER_CENTER, label, l.font(13.5), col);
    ui.add_space(2.0);
    resp.clicked()
}

pub(super) const SWATCHES: [u32; 8] = [0x4faf87, 0xe0703a, 0x9b7be0, 0x4f9be0, 0xe06a9a, 0xe0b03a, 0xd71921, 0xcfcfcf];

impl App {
    pub(super) fn ui_settings(&mut self, ui: &mut Ui, l: &Look) {
        // header
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        ui.painter().text(hr.left_center(), Align2::LEFT_CENTER, l.caps("Settings"), l.font(19.0), l.p.text);
        let cr = Rect::from_center_size(hr.right_center() - vec2(14.0, 0.0), vec2(30.0, 30.0));
        let cresp = ui.interact(cr, Id::new("settings_close"), Sense::click());
        let ch = ui.ctx().animate_bool_with_time(Id::new("settings_close_h"), cresp.hovered(), 0.1);
        ui.painter().rect_filled(cr, l.cr(), l.p.top.gamma_multiply(ch));
        icons::glyph(ui.painter(), cr.center(), Ico::Close, mix(l.p.dim, l.p.text, ch), 18.0);
        if cresp.clicked() {
            self.settings_open = false;
        }

        let before = self.cfg.clone();
        let following = self.theme.using_edots;
        let found = self.theme.shell_found;
        let mut reset = false;
        let mut reload = false;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            // ------------------------------------------------ appearance
            section(ui, l, "Appearance");
            caption(ui, l, "Theme source");
            let cur = match self.cfg.source {
                Source::Auto => 0,
                Source::Edots => 1,
                Source::Standalone => 2,
            };
            if let Some(i) = segmented(ui, l, "source", &["Auto", "Edots", "Standalone"], cur) {
                self.cfg.source = [Source::Auto, Source::Edots, Source::Standalone][i];
            }
            let (msg, col) = if following {
                ("Following the Edots shell: design, mode and colors come from your rice.".to_owned(), l.p.accent)
            } else if found {
                ("Edots config found, but not used. Pick Auto or Edots to follow it.".to_owned(), l.p.dim)
            } else {
                ("Edots config not found — running standalone with the settings below.".to_owned(), l.p.dim)
            };
            hint(ui, l, &msg, col);
            ui.add_space(10.0);

            ui.add_enabled_ui(!following, |ui| {
                caption(ui, l, "Design");
                let cur = match self.cfg.design {
                    Design::Material => 0,
                    Design::Nothing => 1,
                    Design::Linear => 2,
                };
                if let Some(i) = segmented(ui, l, "design", &["Material", "Nothing", "Linear"], cur) {
                    self.cfg.design = [Design::Material, Design::Nothing, Design::Linear][i];
                }
                ui.add_space(6.0);
                caption(ui, l, "Mode");
                let cur = match self.cfg.mode {
                    Mode::Dark => 0,
                    Mode::Light => 1,
                    Mode::System => 2,
                };
                if let Some(i) = segmented(ui, l, "mode", &["Dark", "Light", "System"], cur) {
                    self.cfg.mode = [Mode::Dark, Mode::Light, Mode::System][i];
                }
                ui.add_space(6.0);
                caption(ui, l, "Accent color");
                let enabled = ui.is_enabled();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    let mut options: Vec<Option<u32>> = vec![None];
                    options.extend(SWATCHES.iter().map(|c| Some(*c)));
                    for o in options {
                        let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                        let on = self.cfg.accent == o;
                        let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), on, 0.15);
                        let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && enabled, 0.1);
                        let p = ui.painter();
                        let rad = 11.0 + 1.5 * h;
                        match o {
                            Some(c) => {
                                p.circle_filled(r.center(), rad, hex(c));
                            }
                            None => {
                                p.circle_filled(r.center(), rad, l.p.hi);
                                p.line_segment([r.center() + vec2(-6.0, 6.0), r.center() + vec2(6.0, -6.0)], Stroke::new(1.5, l.p.dim));
                            }
                        }
                        if t > 0.01 {
                            p.circle_stroke(r.center(), 13.5, Stroke::new(2.0, l.p.text.gamma_multiply(t)));
                        }
                        if resp.clicked() && enabled {
                            self.cfg.accent = o;
                            self.tmp.hex = o.map(|a| format!("#{a:06x}")).unwrap_or_default();
                        }
                    }
                });
                ui.add_space(4.0);
                let r = text_field(ui, l, "hex", &mut self.tmp.hex, "Custom #rrggbb (empty = default)");
                if r.lost_focus() {
                    let t = self.tmp.hex.trim().trim_start_matches('#');
                    if t.is_empty() {
                        self.cfg.accent = None;
                    } else if t.len() == 6 {
                        if let Ok(v) = u32::from_str_radix(t, 16) {
                            self.cfg.accent = Some(v);
                        }
                    }
                    self.tmp.hex = self.cfg.accent.map(|a| format!("#{a:06x}")).unwrap_or_default();
                }
            });
            ui.add_space(10.0);

            let mut custom = self.cfg.corner.is_some();
            switch_row(ui, l, "corner", "Custom corner radius", "Override the roundness of the design", &mut custom);
            if custom != self.cfg.corner.is_some() {
                self.cfg.corner = if custom { Some(12) } else { None };
            }
            if let Some(c) = self.cfg.corner {
                let mut v = c as f32;
                ui.spacing_mut().slider_width = ui.available_width() - 60.0;
                if ui.add(egui::Slider::new(&mut v, 0.0..=28.0).integer()).changed() {
                    self.cfg.corner = Some(v as u8);
                }
            }
            ui.add_space(8.0);

            caption(ui, l, "Interface scale");
            ui.spacing_mut().slider_width = ui.available_width() - 60.0;
            let r = ui.add(egui::Slider::new(&mut self.tmp.scale, 0.8..=1.6).step_by(0.05).fixed_decimals(2));
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                self.cfg.ui_scale = self.tmp.scale;
            }
            ui.add_space(8.0);
            caption(ui, l, "Animations");
            let a = self.cfg.anim;
            let cur = if a < 0.05 {
                0
            } else if a < 0.8 {
                1
            } else if a < 1.4 {
                2
            } else {
                3
            };
            if let Some(i) = segmented(ui, l, "anim", &["Off", "Slow", "Normal", "Fast"], cur) {
                self.cfg.anim = [0.0, 0.6, 1.0, 1.8][i];
            }

            // ------------------------------------------------ files
            section(ui, l, "Files & view");
            caption(ui, l, "Default view");
            if let Some(i) = segmented(ui, l, "view", &["List", "Grid"], self.cfg.view_grid as usize) {
                self.cfg.view_grid = i == 1;
            }
            ui.add_space(6.0);
            caption(ui, l, "Sort by");
            let cur = SortKey::ALL.iter().position(|k| *k == self.cfg.sort).unwrap_or(0);
            if let Some(i) = segmented(ui, l, "sort", &["Name", "Size", "Modified", "Type"], cur) {
                self.cfg.sort = SortKey::ALL[i];
            }
            switch_row(ui, l, "desc", "Descending order", "", &mut self.cfg.sort_desc);
            switch_row(ui, l, "hidden", "Show hidden files", "Files starting with a dot (Ctrl+H)", &mut self.cfg.show_hidden);
            switch_row(ui, l, "thumbs", "Image thumbnails", "Grid view; loaded lazily, off saves memory", &mut self.cfg.thumbnails);
            switch_row(ui, l, "single", "Single click to open", "Instead of double click", &mut self.cfg.single_click);
            ui.add_space(6.0);
            caption(ui, l, "Start in");
            let cur = match self.cfg.start {
                Start::Home => 0,
                Start::Last => 1,
                Start::Custom => 2,
            };
            if let Some(i) = segmented(ui, l, "start", &["Home", "Last folder", "Custom"], cur) {
                self.cfg.start = [Start::Home, Start::Last, Start::Custom][i];
            }
            if self.cfg.start == Start::Custom {
                let r = text_field(ui, l, "start", &mut self.tmp.start, "/path/to/folder");
                if r.lost_focus() {
                    self.cfg.start_path = self.tmp.start.trim().to_owned();
                }
                if !self.cfg.start_path.is_empty() && !Path::new(&self.cfg.start_path).is_dir() {
                    hint(ui, l, "This folder does not exist.", l.p.danger);
                }
            }

            // ------------------------------------------------ sidebar
            section(ui, l, "Sidebar");
            switch_row(ui, l, "places", "Show default places", "Home, Documents, Downloads, Trash…", &mut self.cfg.show_places);
            switch_row(ui, l, "devices", "Show devices", "Mounted drives with usage bar", &mut self.cfg.show_devices);
            hint(ui, l, "Pin folders and files with Ctrl+D, the star in the address bar, or the right-click menu. Right-click a pin to rename, recolor, reorder.", l.p.dim);

            // ------------------------------------------------ fonts
            section(ui, l, "Fonts");
            caption(ui, l, "Interface font");
            let r = text_field(ui, l, "uifont", &mut self.tmp.ui_font, "Auto (Google Sans Flex / IBM Plex Sans)");
            if r.lost_focus() {
                self.cfg.ui_font = self.tmp.ui_font.trim().to_owned();
            }
            ui.add_space(4.0);
            caption(ui, l, "Monospace font");
            let r = text_field(ui, l, "monofont", &mut self.tmp.mono_font, "Auto (JetBrains Mono)");
            if r.lost_focus() {
                self.cfg.mono_font = self.tmp.mono_font.trim().to_owned();
            }
            hint(ui, l, "Installed font family name, as shown by fc-list. Falls back to the defaults if not found.", l.p.dim);

            // ------------------------------------------------ config
            section(ui, l, "Config");
            hint(ui, l, &Settings::path().display().to_string(), l.p.dim);
            ui.add_space(8.0);
            if button(ui, l, "Reload theme", false) {
                reload = true;
            }
            if button(ui, l, "Open config folder", false) {
                let _ = std::fs::create_dir_all(Settings::dir());
                fsx::open_external(&Settings::dir());
            }
            if button(ui, l, "Reset to defaults", true) {
                reset = true;
            }
            ui.add_space(20.0);
        });

        if reset {
            let last = self.cfg.last_dir.clone();
            self.cfg = Settings::default();
            self.cfg.last_dir = last;
            self.tmp = Tmp::from(&self.cfg);
        }
        if reload {
            self.theme.force_reload();
        }
        if self.cfg != before {
            self.cfg_changed = true;
        }
    }
}
