//! Lazy image thumbnails: one worker thread, only visible files are requested.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{channel, Receiver, Sender},
};

enum State {
    Pending,
    Ready(TextureHandle),
    Failed,
}

pub struct Thumbs {
    cache: HashMap<PathBuf, State>,
    req: Sender<PathBuf>,
    res: Receiver<(PathBuf, Option<ColorImage>)>,
}

const SIZE: u32 = 160;
const MAX_CACHE: usize = 400;

impl Thumbs {
    pub fn new(ctx: egui::Context) -> Self {
        let (req, req_rx) = channel::<PathBuf>();
        let (res_tx, res) = channel();
        std::thread::spawn(move || {
            for p in req_rx {
                let img = (|| {
                    if std::fs::metadata(&p).ok()?.len() > 48 * 1024 * 1024 {
                        return None;
                    }
                    let im = image::open(&p).ok()?.thumbnail(SIZE, SIZE).to_rgba8();
                    let size = [im.width() as usize, im.height() as usize];
                    Some(ColorImage::from_rgba_unmultiplied(size, im.as_raw()))
                })();
                let _ = res_tx.send((p, img));
                ctx.request_repaint();
            }
        });
        Self { cache: HashMap::new(), req, res }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((p, img)) = self.res.try_recv() {
            let st = match img {
                Some(i) => State::Ready(ctx.load_texture(p.to_string_lossy(), i, TextureOptions::LINEAR)),
                None => State::Failed,
            };
            self.cache.insert(p, st);
        }
        if self.cache.len() > MAX_CACHE {
            self.cache.retain(|_, s| matches!(s, State::Pending));
        }
    }

    pub fn get(&mut self, p: &PathBuf) -> Option<&TextureHandle> {
        if !self.cache.contains_key(p) {
            self.cache.insert(p.clone(), State::Pending);
            let _ = self.req.send(p.clone());
            return None;
        }
        match self.cache.get(p) {
            Some(State::Ready(t)) => Some(t),
            _ => None,
        }
    }
}
