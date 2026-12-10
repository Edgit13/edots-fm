//! Recursive background search (Nautilus-style): file names, optional file
//! contents, filters by type and modification time. Streams results in batches.

use crate::fsx::{self, Entry, Kind};
use eframe::egui;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver},
        Arc,
    },
    time::{Duration, Instant, SystemTime},
};

pub const MAX_RESULTS: usize = 5000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Age {
    Any,
    Day,
    Week,
    Month,
    Year,
}

impl Age {
    pub const ALL: [Age; 5] = [Age::Any, Age::Day, Age::Week, Age::Month, Age::Year];
    pub fn name(self) -> &'static str {
        match self {
            Age::Any => "Any time",
            Age::Day => "24 hours",
            Age::Week => "7 days",
            Age::Month => "30 days",
            Age::Year => "Year",
        }
    }
    fn secs(self) -> Option<u64> {
        match self {
            Age::Any => None,
            Age::Day => Some(86_400),
            Age::Week => Some(7 * 86_400),
            Age::Month => Some(30 * 86_400),
            Age::Year => Some(365 * 86_400),
        }
    }
}

#[derive(Clone)]
pub struct Query {
    pub text: String,
    pub root: PathBuf,
    pub kind: Option<Kind>,
    pub age: Age,
    pub contents: bool,
    pub hidden: bool,
}

pub enum Msg {
    /// new results, total entries scanned so far
    Batch(Vec<Entry>, u64),
    /// scanned, truncated
    Done(u64, bool),
}

pub struct Handle {
    pub rx: Receiver<Msg>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn skipped(p: &Path) -> bool {
    matches!(p.to_str(), Some("/proc" | "/sys" | "/dev" | "/run" | "/lost+found"))
}

fn file_contains(p: &Path, needle: &str) -> bool {
    let Ok(md) = fs::metadata(p) else { return false };
    if !md.is_file() || md.len() == 0 || md.len() > 4 * 1024 * 1024 {
        return false;
    }
    let Ok(mut f) = fs::File::open(p) else { return false };
    let mut buf = Vec::with_capacity(md.len() as usize);
    if f.read_to_end(&mut buf).is_err() || buf[..buf.len().min(4096)].contains(&0) {
        return false;
    }
    String::from_utf8_lossy(&buf).to_lowercase().contains(needle)
}

pub fn spawn(q: Query, ctx: egui::Context) -> Handle {
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        let tokens: Vec<String> = q.text.split_whitespace().map(|t| t.to_lowercase()).collect();
        let needle = q.text.trim().to_lowercase();
        let now = SystemTime::now();
        let max_age = q.age.secs().map(Duration::from_secs);
        let mut stack = vec![q.root.clone()];
        let (mut scanned, mut found) = (0u64, 0usize);
        let mut batch: Vec<Entry> = Vec::new();
        let mut last = Instant::now();
        let flush = |batch: &mut Vec<Entry>, scanned: u64, last: &mut Instant| {
            let _ = tx.send(Msg::Batch(std::mem::take(batch), scanned));
            ctx.request_repaint();
            *last = Instant::now();
        };
        while let Some(dir) = stack.pop() {
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                if c2.load(Ordering::Relaxed) {
                    return;
                }
                scanned += 1;
                if last.elapsed() > Duration::from_millis(90) && (!batch.is_empty() || scanned % 64 == 0) {
                    flush(&mut batch, scanned, &mut last);
                }
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') && !q.hidden {
                    continue;
                }
                let Ok(ft) = e.file_type() else { continue };
                let path = e.path();
                let is_dir = ft.is_dir();
                if is_dir && !skipped(&path) {
                    stack.push(path.clone());
                }
                if let Some(k) = q.kind {
                    let kind = if is_dir { Kind::Folder } else { fsx::kind_of(&Path::new(&name).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default()) };
                    if kind != k {
                        continue;
                    }
                }
                let lname = name.to_lowercase();
                let mut hit = tokens.iter().all(|t| lname.contains(t.as_str()));
                if !hit && q.contents && !is_dir && !needle.is_empty() {
                    hit = file_contains(&path, &needle);
                }
                if !hit {
                    continue;
                }
                let ent = fsx::make_entry(&e);
                if let Some(max) = max_age {
                    match ent.modified.and_then(|m| now.duration_since(m).ok()) {
                        Some(age) if age <= max => {}
                        _ => continue,
                    }
                }
                batch.push(ent);
                found += 1;
                if batch.len() >= 60 {
                    flush(&mut batch, scanned, &mut last);
                }
                if found >= MAX_RESULTS {
                    let _ = tx.send(Msg::Batch(std::mem::take(&mut batch), scanned));
                    let _ = tx.send(Msg::Done(scanned, true));
                    ctx.request_repaint();
                    return;
                }
            }
        }
        let _ = tx.send(Msg::Batch(std::mem::take(&mut batch), scanned));
        let _ = tx.send(Msg::Done(scanned, false));
        ctx.request_repaint();
    });
    Handle { rx, cancel }
}
