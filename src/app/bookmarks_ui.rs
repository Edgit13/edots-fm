//! Pinned items in the sidebar: click, middle-click, drag to reorder,
//! right-click menu, edit dialog (name / icon / color).

use super::settings_ui::{button, caption, hint, text_field, SWATCHES};
use super::*;
use crate::{bookmarks::Bookmark, theme::hex};

pub(super) struct MarkEdit {
    pub idx: usize,
    pub name: String,
    pub glyph: String,
    pub color: Option<u32>,
}

const GLYPHS: [&str; 24] = [
    "⭐", "🏠", "📁", "📂", "📄", "💼", "🎵", "🎬", "🖼", "🎮", "💻", "🔧", "⚙", "📚", "🎓", "☁", "🔒", "❤", "🔥", "🌐", "📷", "🚀", "💾", "📦",
];

fn mark_color(l: &Look, b: &Bookmark) -> Color32 {
    b.color.map(hex).unwrap_or_else(|| icons::kind_color(l, b.kind))
}

fn mark_icon(ui: &Ui, center: Pos2, b: &Bookmark, l: &Look, col: Color32) {
    let p = ui.painter();
    if !b.glyph.is_empty() {
        p.text(center, Align2::CENTER_CENTER, &b.glyph, FontId::proportional(17.0), col);
    } else {
        let r = Rect::from_center_size(center, vec2(20.0, 20.0));
        if b.kind == Kind::Folder {
            icons::folder(p, r, col, l);
        } else {
            icons::file(p, r, col, &b.ext(), l);
        }
    }
}

impl App {
    pub(super) fn is_pinned(&self, p: &Path) -> bool {
        self.marks.iter().any(|m| m.path == p)
    }

    pub(super) fn save_marks(&self) {
        crate::bookmarks::save(&self.marks);
    }

    pub(super) fn toggle_pins(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if paths.iter().all(|p| self.is_pinned(p)) {
            self.marks.retain(|m| !paths.contains(&m.path));
            self.toast(ctx, "Removed from pinned", false);
        } else {
            for p in paths {
                if !self.is_pinned(&p) {
                    self.marks.push(Bookmark::new(p));
                }
            }
            self.toast(ctx, "Pinned to sidebar", false);
        }
        self.save_marks();
    }

    pub(super) fn ui_pinned(&mut self, ui: &mut Ui, l: &Look) {
        self.mark_rects.clear();
        self.side_section(ui, l, "Pinned");
        if self.marks.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            ui.painter().text(r.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "Ctrl+D to pin a folder", l.font(12.5), l.p.dim.gamma_multiply(0.7));
        }
        for i in 0..self.marks.len() {
            self.mark_item(ui, l, i);
        }
        self.mark_drag_overlay(ui, l);
    }

    fn mark_item(&mut self, ui: &mut Ui, l: &Look, idx: usize) {
        let b = self.marks[idx].clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        self.mark_rects.push(rect);
        let id = ui.id().with(("mark", &b.path));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        let active = self.t().path == b.path;
        let hov = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered() && self.mark_drag.is_none(), 0.12);
        let sel = ui.ctx().animate_bool_with_time(id.with("s"), active, 0.18);
        let dragging = self.mark_drag == Some(idx);
        let alpha = if dragging {
            0.3
        } else if b.missing {
            0.5
        } else {
            1.0
        };
        paint_item_bg(ui, rect, l, hov, sel, alpha);
        let col = mark_color(l, &b).gamma_multiply(alpha);
        mark_icon(ui, pos2(rect.left() + 22.0, rect.center().y), &b, l, col);
        let tcol = mix(l.p.dim, l.p.text, hov.max(sel)).gamma_multiply(alpha);
        let clip = Rect::from_min_max(rect.min, pos2(rect.right() - 6.0, rect.bottom()));
        text_at(ui, clip, pos2(rect.left() + 40.0, rect.center().y), Align2::LEFT_CENTER, &b.label(), l.font(14.0), tcol);

        if resp.drag_started() {
            self.mark_drag = Some(idx);
        }
        if resp.clicked() {
            if b.missing {
                self.toast(ui.ctx(), format!("Not found: {}", b.path.display()), true);
            } else {
                self.acts.push(Act::Go(b.path.clone()));
            }
        }
        if resp.middle_clicked() && b.kind == Kind::Folder && !b.missing {
            self.acts.push(Act::NewTab(b.path.clone()));
        }
        resp.context_menu(|ui| self.mark_menu(ui, idx, &b));
        if self.mark_drag.is_none() {
            let tip = if b.missing { format!("Not found: {}", b.path.display()) } else { b.path.display().to_string() };
            let _ = resp.on_hover_text(tip);
        }
    }

    fn mark_menu(&mut self, ui: &mut Ui, idx: usize, b: &Bookmark) {
        ui.set_min_width(190.0);
        let mut v: Vec<Act> = vec![];
        let item = |ui: &mut Ui, label: &str, a: Act, v: &mut Vec<Act>| {
            if ui.button(label).clicked() {
                v.push(a);
                ui.close_menu();
            }
        };
        item(ui, "Open", Act::Go(b.path.clone()), &mut v);
        if b.kind == Kind::Folder {
            item(ui, "Open in new tab", Act::NewTab(b.path.clone()), &mut v);
        } else {
            item(ui, "Show in folder", Act::Reveal(b.path.clone()), &mut v);
        }
        ui.separator();
        item(ui, "Edit… (name, icon, color)", Act::EditMark(idx), &mut v);
        if idx > 0 {
            item(ui, "Move up", Act::MarkMove(idx, -1), &mut v);
        }
        if idx + 1 < self.marks.len() {
            item(ui, "Move down", Act::MarkMove(idx, 1), &mut v);
        }
        item(ui, "Remove from pinned", Act::MarkRemove(idx), &mut v);
        ui.separator();
        if ui.button("Copy path").clicked() {
            ui.ctx().copy_text(b.path.to_string_lossy().into_owned());
            ui.close_menu();
        }
        self.acts.extend(v);
    }

    fn mark_drag_overlay(&mut self, ui: &mut Ui, l: &Look) {
        let Some(d) = self.mark_drag else { return };
        let ctx = ui.ctx().clone();
        let ptr = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos()));
        let released = ctx.input(|i| i.pointer.any_released() || !i.pointer.any_down());
        let n = self.mark_rects.len();
        if let (Some(pp), true) = (ptr, n > 0 && d < n) {
            let mut target = n;
            for (i, r) in self.mark_rects.iter().enumerate() {
                if pp.y < r.center().y {
                    target = i;
                    break;
                }
            }
            let y = if target < n { self.mark_rects[target].top() } else { self.mark_rects[n - 1].bottom() };
            let r0 = self.mark_rects[0];
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::new("mark_ghost")));
            painter.rect_filled(Rect::from_min_size(pos2(r0.left() + 4.0, y - 1.0), vec2(r0.width() - 8.0, 2.0)), 1.0, l.p.accent);
            let gr = Rect::from_min_size(pp + vec2(12.0, -14.0), vec2(150.0, 28.0));
            painter.rect_filled(gr, l.cr(), l.p.top);
            painter.rect_stroke(gr, l.cr(), Stroke::new(1.0, l.p.accent), StrokeKind::Inside);
            painter.text(gr.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, self.marks[d].label(), l.font(13.0), l.p.text);
            if released {
                let item = self.marks.remove(d);
                let ins = if target > d { target - 1 } else { target };
                self.marks.insert(ins.min(self.marks.len()), item);
                self.save_marks();
                self.mark_drag = None;
            }
            ctx.request_repaint();
        } else {
            self.mark_drag = None;
        }
    }

    pub(super) fn ui_mark_dialog(&mut self, ctx: &Context, l: &Look) {
        let Some(mut ed) = self.mark_edit.take() else { return };
        if ed.idx >= self.marks.len() {
            return;
        }
        let (mut keep, mut save, mut remove) = (true, false, false);
        let base = self.marks[ed.idx].clone();
        let modal = egui::Modal::new(Id::new("mark_dialog"))
            .frame(Frame::popup(&ctx.style()).corner_radius(l.card()).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(egui::RichText::new("Edit pin").font(l.font(17.0)).color(l.p.text));
                ui.add_space(8.0);

                let mut tmp = base.clone();
                tmp.name = ed.name.clone();
                tmp.glyph = ed.glyph.clone();
                tmp.color = ed.color;
                let col = mark_color(l, &tmp);
                let (pr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                ui.painter().rect_filled(pr, l.cr(), l.p.bg);
                mark_icon(ui, pr.left_center() + vec2(26.0, 0.0), &tmp, l, col);
                ui.painter().text(pr.left_center() + vec2(52.0, 0.0), Align2::LEFT_CENTER, tmp.label(), l.font(15.0), l.p.text);

                ui.add_space(10.0);
                caption(ui, l, "Name");
                text_field(ui, l, "mark_name", &mut ed.name, &base.label());

                ui.add_space(8.0);
                caption(ui, l, "Icon");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    let mut cell = |ui: &mut Ui, g: &str| {
                        let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                        let on = ed.glyph == g;
                        let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.1);
                        let p = ui.painter();
                        p.rect_filled(r, l.cr(), mix(l.p.bg, l.p.top, h));
                        if on {
                            p.rect_stroke(r, l.cr(), Stroke::new(1.5, l.p.accent), StrokeKind::Inside);
                        }
                        if g.is_empty() {
                            let mut d = base.clone();
                            d.glyph.clear();
                            mark_icon(ui, r.center(), &d, l, col);
                        } else {
                            p.text(r.center(), Align2::CENTER_CENTER, g, FontId::proportional(17.0), col);
                        }
                        if resp.clicked() {
                            ed.glyph = g.to_owned();
                        }
                    };
                    cell(ui, "");
                    for g in GLYPHS {
                        cell(ui, g);
                    }
                });
                ui.add_space(4.0);
                text_field(ui, l, "mark_glyph", &mut ed.glyph, "Custom: any emoji or letter");
                if ed.glyph.chars().count() > 2 {
                    ed.glyph = ed.glyph.chars().take(2).collect();
                }

                ui.add_space(8.0);
                caption(ui, l, "Color");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    let mut opts: Vec<Option<u32>> = vec![None];
                    opts.extend(SWATCHES.iter().map(|c| Some(*c)));
                    for o in opts {
                        let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                        let on = ed.color == o;
                        let p = ui.painter();
                        match o {
                            Some(c) => {
                                p.circle_filled(r.center(), 10.0, hex(c));
                            }
                            None => {
                                p.circle_filled(r.center(), 10.0, l.p.hi);
                                p.line_segment([r.center() + vec2(-5.0, 5.0), r.center() + vec2(5.0, -5.0)], Stroke::new(1.5, l.p.dim));
                            }
                        }
                        if on {
                            p.circle_stroke(r.center(), 12.5, Stroke::new(2.0, l.p.text));
                        }
                        if resp.clicked() {
                            ed.color = o;
                        }
                    }
                });
                ui.add_space(6.0);
                hint(ui, l, &base.path.display().to_string(), l.p.dim);
                ui.add_space(10.0);
                ui.columns(3, |c| {
                    if button(&mut c[0], l, "Save", false) {
                        save = true;
                        keep = false;
                    }
                    if button(&mut c[1], l, "Cancel", false) {
                        keep = false;
                    }
                    if button(&mut c[2], l, "Remove", true) {
                        remove = true;
                        keep = false;
                    }
                });
            });
        if modal.should_close() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            keep = false;
        }
        if save {
            let b = &mut self.marks[ed.idx];
            b.name = ed.name.trim().to_owned();
            b.glyph = ed.glyph.trim().to_owned();
            b.color = ed.color;
            self.save_marks();
        }
        if remove {
            self.marks.remove(ed.idx);
            self.save_marks();
        }
        if keep {
            self.mark_edit = Some(ed);
        }
    }
}
