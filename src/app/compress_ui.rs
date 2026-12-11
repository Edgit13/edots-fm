//! "Compress…" dialog (Nautilus style): name, format, level, password, split volumes.

use super::settings_ui::{button, caption, hint, text_field};
use super::*;
use crate::compress::{self, Fmt, Level, Spec, ZipEnc};

pub(super) struct CompressDlg {
    items: Vec<PathBuf>,
    dir: PathBuf,
    name: String,
    fmt: Fmt,
    level: Level,
    pw: String,
    pw2: String,
    show: bool,
    zip_enc: ZipEnc,
    enc_names: bool,
    split: String,
    note: Option<String>,
}

fn pw_field(ui: &mut Ui, l: &Look, id: &str, buf: &mut String, hint_text: &str, show: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let fid = Id::new(("pw", id));
    let focus = ui.memory(|m| m.has_focus(fid));
    let ring = ui.ctx().animate_bool_with_time(fid.with("r"), focus, 0.12);
    ui.painter().rect_filled(rect, l.cr(), l.p.bg);
    let stroke = if l.design == Design::Material { Stroke::new(1.5, l.p.accent.gamma_multiply(ring)) } else { Stroke::new(1.0, mix(l.p.outline, l.p.accent, ring)) };
    ui.painter().rect_stroke(rect, l.cr(), stroke, StrokeKind::Inside);
    ui.put(
        rect.shrink2(vec2(10.0, 0.0)),
        egui::TextEdit::singleline(buf)
            .id(fid)
            .password(!show)
            .frame(false)
            .hint_text(egui::RichText::new(hint_text).color(l.p.dim.gamma_multiply(0.7)))
            .font(l.font(13.5))
            .vertical_align(Align::Center)
            .desired_width(rect.width() - 20.0),
    )
}

impl App {
    pub(super) fn open_compress(&mut self, items: Vec<PathBuf>) {
        if items.is_empty() {
            return;
        }
        let dir = items[0].parent().map(|p| p.to_path_buf()).unwrap_or_else(|| self.t().path.clone());
        let name = if items.len() == 1 {
            let n = items[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if items[0].is_dir() {
                n
            } else {
                Path::new(&n).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(n)
            }
        } else {
            "Archive".to_owned()
        };
        self.compress = Some(CompressDlg {
            items,
            dir,
            name,
            fmt: Fmt::Zip,
            level: Level::Normal,
            pw: String::new(),
            pw2: String::new(),
            show: false,
            zip_enc: ZipEnc::Aes256,
            enc_names: true,
            split: String::new(),
            note: None,
        });
    }

    fn compress_spec(d: &CompressDlg) -> Result<Spec, String> {
        let name = d.name.trim();
        if name.is_empty() || name.contains('/') {
            return Err("Enter an archive name (no “/”)".into());
        }
        let password = if d.fmt.has_password() { d.pw.clone() } else { String::new() };
        if !password.is_empty() && d.pw != d.pw2 {
            return Err("The two passwords do not match".into());
        }
        let split_mb = if d.fmt.can_split() && !d.split.trim().is_empty() {
            match d.split.trim().parse::<u64>() {
                Ok(n) if n > 0 => Some(n),
                _ => return Err("Volume size must be a whole number of MB".into()),
            }
        } else {
            None
        };
        compress::check(d.fmt, d.zip_enc, !password.is_empty())?;
        let out = fsx::unique_path(&d.dir.join(format!("{name}{}", d.fmt.ext())));
        Ok(Spec { items: d.items.clone(), out, fmt: d.fmt, level: d.level, password, zip_enc: d.zip_enc, encrypt_names: d.enc_names, split_mb })
    }

    pub(super) fn ui_compress_dialog(&mut self, ctx: &Context, l: &Look) {
        let Some(mut d) = self.compress.take() else { return };
        let (mut keep, mut create) = (true, false);
        let modal = egui::Modal::new(Id::new("compress_dialog"))
            .frame(Frame::popup(&ctx.style()).corner_radius(l.card()).inner_margin(Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(egui::RichText::new("Compress").font(l.font(18.0)).color(l.p.text));
                let what = if d.items.len() == 1 {
                    d.items[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                } else {
                    format!("{} items", d.items.len())
                };
                hint(ui, l, &format!("{what}  →  {}", d.dir.display()), l.p.dim);
                ui.add_space(8.0);

                caption(ui, l, "Archive name");
                text_field(ui, l, "comp_name", &mut d.name, "Archive");
                hint(ui, l, &format!("{}{}", d.name.trim(), d.fmt.ext()), l.p.accent);

                ui.add_space(8.0);
                caption(ui, l, "Format");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for f in Fmt::ALL {
                        if chip(ui, l, "cfmt", f.ext(), d.fmt == f) {
                            d.note = None;
                            match compress::check(f, d.zip_enc, false) {
                                Ok(()) => d.fmt = f,
                                Err(e) => d.note = Some(e),
                            }
                        }
                    }
                });
                if let Some(n) = &d.note {
                    hint(ui, l, n, l.p.danger);
                }

                if d.fmt.has_level() {
                    ui.add_space(8.0);
                    caption(ui, l, "Compression");
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for (lv, name) in [(Level::Fast, "Fast"), (Level::Normal, "Normal"), (Level::Best, "Best (slow)")] {
                            if chip(ui, l, "clevel", name, d.level == lv) {
                                d.level = lv;
                            }
                        }
                    });
                }

                if d.fmt.has_password() {
                    ui.add_space(8.0);
                    caption(ui, l, "Password (optional)");
                    pw_field(ui, l, "pw1", &mut d.pw, "Leave empty for no encryption", d.show);
                    if !d.pw.is_empty() {
                        ui.add_space(4.0);
                        pw_field(ui, l, "pw2", &mut d.pw2, "Repeat password", d.show);
                        ui.horizontal(|ui| {
                            if chip(ui, l, "cshow", "Show password", d.show) {
                                d.show = !d.show;
                            }
                            if d.fmt == Fmt::SevenZ && chip(ui, l, "cnames", "Encrypt file names", d.enc_names) {
                                d.enc_names = !d.enc_names;
                            }
                        });
                        if d.fmt == Fmt::Zip {
                            ui.add_space(4.0);
                            caption(ui, l, "Encryption");
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                if chip(ui, l, "cenc", "AES-256 (strong)", d.zip_enc == ZipEnc::Aes256) {
                                    d.zip_enc = ZipEnc::Aes256;
                                }
                                if chip(ui, l, "cenc", "ZipCrypto (compatible)", d.zip_enc == ZipEnc::Legacy) {
                                    d.zip_enc = ZipEnc::Legacy;
                                }
                            });
                            let (txt, col) = if d.zip_enc == ZipEnc::Aes256 {
                                ("AES-256 opens in 7-Zip, Keka, WinRAR, Ark — not in the Windows Explorer or plain `unzip`.", l.p.dim)
                            } else {
                                ("Weak legacy encryption that opens everywhere. The password is visible to other local users in `ps` while the archive is being created.", l.p.danger)
                            };
                            hint(ui, l, txt, col);
                        }
                    }
                } else {
                    ui.add_space(6.0);
                    hint(ui, l, "Password protection is available for .zip and .7z.", l.p.dim);
                }

                if d.fmt.can_split() {
                    ui.add_space(8.0);
                    caption(ui, l, "Split into volumes (MB, optional)");
                    text_field(ui, l, "comp_split", &mut d.split, "e.g. 100  (empty = one file)");
                }

                ui.add_space(12.0);
                let verdict = Self::compress_spec(&d);
                if let Err(e) = &verdict {
                    if d.note.is_none() {
                        hint(ui, l, e, l.p.danger);
                    }
                }
                ui.columns(2, |c| {
                    if button(&mut c[0], l, "Create", false) && verdict.is_ok() {
                        create = true;
                        keep = false;
                    }
                    if button(&mut c[1], l, "Cancel", false) {
                        keep = false;
                    }
                });
                if ui.input(|i| i.key_pressed(Key::Enter)) && verdict.is_ok() {
                    create = true;
                    keep = false;
                }
            });
        if modal.should_close() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            keep = false;
        }
        if create {
            if let Ok(spec) = Self::compress_spec(&d) {
                self.jobs.push(compress::spawn(spec, ctx.clone()));
            }
        }
        if keep {
            self.compress = Some(d);
        }
    }
}
