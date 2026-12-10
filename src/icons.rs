//! Icons drawn with the egui painter, so they follow the active design
//! (filled tonal in Material, outline in Nothing / Linear) and need no fonts.

use crate::{
    fsx::Kind,
    theme::{hex, mix, Design, Look},
};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Painter, Rect, Shape, Stroke, StrokeKind};

pub fn kind_color(l: &Look, k: Kind) -> Color32 {
    let p = &l.p;
    match l.design {
        Design::Nothing => {
            if k == Kind::Folder {
                p.text
            } else {
                p.dim
            }
        }
        Design::Linear => {
            if k == Kind::Folder {
                p.accent
            } else {
                p.dim
            }
        }
        Design::Material => {
            let base = match k {
                Kind::Folder => return p.accent,
                Kind::Image => hex(0x6fcf97),
                Kind::Audio => hex(0xf2c94c),
                Kind::Video => hex(0xeb5757),
                Kind::Archive => hex(0xf2994a),
                Kind::Code => hex(0x56ccf2),
                Kind::Doc => hex(0x9b8cff),
                Kind::Pdf => hex(0xff6b6b),
                Kind::Other => return p.dim,
            };
            mix(p.accent, base, 0.7)
        }
    }
}

fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

pub fn folder(p: &Painter, rect: Rect, col: Color32, l: &Look) {
    let r = rect.shrink(rect.width() * 0.05);
    let (w, h) = (r.width(), r.height());
    let top = r.top() + h * 0.14;
    let tab = Rect::from_min_size(pos2(r.left(), top), vec2(w * 0.46, h * 0.26));
    let body = Rect::from_min_max(pos2(r.left(), top + h * 0.14), pos2(r.right(), r.bottom() - h * 0.08));
    let rad = match l.design {
        Design::Material => w * 0.14,
        Design::Nothing => w * 0.1,
        Design::Linear => 1.0,
    };
    match l.design {
        Design::Material => {
            p.rect_filled(tab, cr(rad), mix(col, Color32::BLACK, 0.18));
            p.rect_filled(body, cr(rad), col);
        }
        _ => {
            let st = Stroke::new((w / 20.0).max(1.2), col);
            p.rect_stroke(tab, cr(rad), st, StrokeKind::Inside);
            p.rect_filled(body, cr(rad), l.p.bg);
            p.rect_stroke(body, cr(rad), st, StrokeKind::Inside);
            if l.design == Design::Nothing {
                p.circle_filled(pos2(body.right() - w * 0.16, body.center().y), w * 0.05, l.p.accent);
            }
        }
    }
}

pub fn file(p: &Painter, rect: Rect, col: Color32, ext: &str, l: &Look) {
    let (w, h) = (rect.width() * 0.72, rect.height() * 0.92);
    let r = Rect::from_center_size(rect.center(), vec2(w, h));
    let f = w * 0.34;
    let pts = vec![
        pos2(r.left(), r.top()),
        pos2(r.right() - f, r.top()),
        pos2(r.right(), r.top() + f),
        pos2(r.right(), r.bottom()),
        pos2(r.left(), r.bottom()),
    ];
    let st = Stroke::new((rect.width() / 22.0).max(1.1), col);
    let fill = if l.design == Design::Material { mix(l.p.hi, col, 0.16) } else { l.p.bg };
    p.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
    let mut closed = pts;
    closed.push(closed[0]);
    p.add(Shape::line(closed, st));
    p.add(Shape::line(vec![pos2(r.right() - f, r.top()), pos2(r.right() - f, r.top() + f), pos2(r.right(), r.top() + f)], st));
    if rect.width() >= 30.0 && !ext.is_empty() && ext.len() <= 4 {
        p.text(
            pos2(r.center().x, r.bottom() - h * 0.24),
            Align2::CENTER_CENTER,
            ext.to_uppercase(),
            egui::FontId::monospace((rect.width() * 0.2).clamp(7.0, 14.0)),
            col,
        );
    }
}

pub fn entry_icon(p: &Painter, rect: Rect, kind: Kind, ext: &str, l: &Look, alpha: f32) {
    let col = kind_color(l, kind).gamma_multiply(alpha);
    if kind == Kind::Folder {
        folder(p, rect, col, l);
    } else {
        file(p, rect, col, ext, l);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Ico {
    Back,
    Forward,
    Up,
    Refresh,
    Grid,
    List,
    Eye,
    EyeOff,
    Plus,
    Close,
    Search,
    Sort,
    Chevron,
    Gear,
    Filter,
    Star,
    StarFilled,
}

pub fn glyph(p: &Painter, c: egui::Pos2, ico: Ico, col: Color32, s: f32) {
    let st = Stroke::new(1.7, col);
    let line = |pts: Vec<egui::Pos2>| {
        p.add(Shape::line(pts, st));
    };
    match ico {
        Ico::Back => line(vec![c + vec2(0.3 * s, -0.5 * s), c + vec2(-0.3 * s, 0.0), c + vec2(0.3 * s, 0.5 * s)]),
        Ico::Forward => line(vec![c + vec2(-0.3 * s, -0.5 * s), c + vec2(0.3 * s, 0.0), c + vec2(-0.3 * s, 0.5 * s)]),
        Ico::Chevron => {
            let st2 = Stroke::new(1.3, col);
            p.add(Shape::line(vec![c + vec2(-0.14 * s, -0.3 * s), c + vec2(0.14 * s, 0.0), c + vec2(-0.14 * s, 0.3 * s)], st2));
        }
        Ico::Up => {
            line(vec![c + vec2(0.0, 0.5 * s), c + vec2(0.0, -0.5 * s)]);
            line(vec![c + vec2(-0.4 * s, -0.1 * s), c + vec2(0.0, -0.5 * s), c + vec2(0.4 * s, -0.1 * s)]);
        }
        Ico::Refresh => {
            let n = 22;
            let pts: Vec<_> = (0..=n)
                .map(|i| {
                    let a = -0.6 + (i as f32 / n as f32) * 5.0;
                    c + vec2(a.cos(), a.sin()) * (0.5 * s)
                })
                .collect();
            let end = *pts.last().unwrap();
            p.add(Shape::line(pts, st));
            line(vec![end + vec2(-0.05 * s, -0.32 * s), end, end + vec2(0.32 * s, -0.04 * s)]);
        }
        Ico::Grid => {
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let r = Rect::from_center_size(c + vec2(dx * 0.27 * s, dy * 0.27 * s), vec2(0.4 * s, 0.4 * s));
                p.rect_stroke(r, cr(1.5), Stroke::new(1.5, col), StrokeKind::Inside);
            }
        }
        Ico::List => {
            for dy in [-0.4, 0.0, 0.4] {
                let y = dy * s;
                p.circle_filled(c + vec2(-0.5 * s, y), 1.2, col);
                line(vec![c + vec2(-0.25 * s, y), c + vec2(0.55 * s, y)]);
            }
        }
        Ico::Eye | Ico::EyeOff => {
            let pts: Vec<_> = (0..=20)
                .map(|i| {
                    let t = i as f32 / 20.0 * std::f32::consts::TAU;
                    c + vec2(t.cos() * 0.62 * s, t.sin() * 0.34 * s)
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(1.5, col)));
            p.circle_filled(c, 0.14 * s, col);
            if ico == Ico::EyeOff {
                line(vec![c + vec2(-0.5 * s, 0.5 * s), c + vec2(0.5 * s, -0.5 * s)]);
            }
        }
        Ico::Plus => {
            line(vec![c + vec2(-0.4 * s, 0.0), c + vec2(0.4 * s, 0.0)]);
            line(vec![c + vec2(0.0, -0.4 * s), c + vec2(0.0, 0.4 * s)]);
        }
        Ico::Close => {
            let st2 = Stroke::new(1.4, col);
            p.line_segment([c + vec2(-0.28 * s, -0.28 * s), c + vec2(0.28 * s, 0.28 * s)], st2);
            p.line_segment([c + vec2(-0.28 * s, 0.28 * s), c + vec2(0.28 * s, -0.28 * s)], st2);
        }
        Ico::Search => {
            p.circle_stroke(c + vec2(-0.08 * s, -0.08 * s), 0.34 * s, st);
            line(vec![c + vec2(0.17 * s, 0.17 * s), c + vec2(0.5 * s, 0.5 * s)]);
        }
        Ico::Star | Ico::StarFilled => {
            let pts: Vec<_> = (0..10)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                    let r = if i % 2 == 0 { 0.52 * s } else { 0.22 * s };
                    c + vec2(a.cos(), a.sin()) * r + vec2(0.0, 0.03 * s)
                })
                .collect();
            if ico == Ico::StarFilled {
                p.add(Shape::convex_polygon(pts.clone(), col, Stroke::new(1.2, col)));
            } else {
                let mut closed = pts;
                closed.push(closed[0]);
                p.add(Shape::line(closed, Stroke::new(1.5, col)));
            }
        }
        Ico::Filter => {
            let pts = vec![
                c + vec2(-0.5 * s, -0.4 * s),
                c + vec2(0.5 * s, -0.4 * s),
                c + vec2(0.1 * s, 0.05 * s),
                c + vec2(0.1 * s, 0.5 * s),
                c + vec2(-0.1 * s, 0.35 * s),
                c + vec2(-0.1 * s, 0.05 * s),
                c + vec2(-0.5 * s, -0.4 * s),
            ];
            p.add(Shape::line(pts, st));
        }
        Ico::Gear => {
            p.circle_stroke(c, 0.2 * s, st);
            p.circle_stroke(c, 0.36 * s, Stroke::new(1.5, col));
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * (0.36 * s), c + d * (0.52 * s)], Stroke::new(2.2, col));
            }
        }
        Ico::Sort => {
            for (i, w) in [0.9, 0.6, 0.3].iter().enumerate() {
                let y = (-0.4 + i as f32 * 0.4) * s;
                line(vec![c + vec2(-0.5 * s, y), c + vec2((-0.5 + w) * s, y)]);
            }
        }
    }
}
