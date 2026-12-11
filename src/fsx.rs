//! Filesystem layer: directory listing, sorting, background jobs, XDG trash,
//! places and mounts. No UI code here.

use eframe::egui;
use std::{
    cmp::Ordering,
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering as AO},
        mpsc::{channel, Receiver},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Folder,
    Image,
    Audio,
    Video,
    Archive,
    Code,
    Doc,
    Pdf,
    Other,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Folder => "Folder",
            Kind::Image => "Image",
            Kind::Audio => "Audio",
            Kind::Video => "Video",
            Kind::Archive => "Archive",
            Kind::Code => "Code",
            Kind::Doc => "Document",
            Kind::Pdf => "PDF",
            Kind::Other => "File",
        }
    }
}

pub fn kind_of(ext: &str) -> Kind {
    match ext {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "avif" | "ico" | "tiff" | "heic" => Kind::Image,
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" | "aac" => Kind::Audio,
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" => Kind::Video,
        "zip" | "tar" | "gz" | "xz" | "zst" | "bz2" | "7z" | "rar" | "deb" | "rpm" | "iso" => Kind::Archive,
        "rs" | "py" | "js" | "ts" | "c" | "h" | "cpp" | "hpp" | "go" | "java" | "sh" | "fish" | "lua" | "qml" | "json"
        | "toml" | "yaml" | "yml" | "css" | "html" | "nix" | "conf" | "ini" | "edot" => Kind::Code,
        "txt" | "md" | "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "csv" => Kind::Doc,
        "pdf" => Kind::Pdf,
        _ => Kind::Other,
    }
}

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_link: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub hidden: bool,
    pub ext: String,
    pub kind: Kind,
}

pub fn make_entry(e: &fs::DirEntry) -> Entry {
    let name = e.file_name().to_string_lossy().into_owned();
    let p = e.path();
    let is_link = e.file_type().map(|t| t.is_symlink()).unwrap_or(false);
    let md = if is_link { fs::metadata(&p).ok() } else { e.metadata().ok() };
    let is_dir = md.as_ref().map(|m| m.is_dir()).unwrap_or(false);
    let ext = if is_dir { String::new() } else { p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() };
    let kind = if is_dir { Kind::Folder } else { kind_of(&ext) };
    Entry {
        hidden: name.starts_with('.'),
        name,
        path: p,
        is_dir,
        is_link,
        size: md.as_ref().map(|m| if m.is_dir() { 0 } else { m.len() }).unwrap_or(0),
        modified: md.and_then(|m| m.modified().ok()),
        ext,
        kind,
    }
}

pub fn read_dir(path: &Path) -> io::Result<Vec<Entry>> {
    let mut v = Vec::new();
    for e in fs::read_dir(path)? {
        let Ok(e) = e else { continue };
        v.push(make_entry(&e));
    }
    Ok(v)
}

pub fn spawn_read(path: PathBuf, ctx: egui::Context) -> Receiver<io::Result<Vec<Entry>>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_dir(&path));
        ctx.request_repaint();
    });
    rx
}

// ------------------------------------------------------------------ sorting

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Modified,
    Kind,
}

impl SortKey {
    pub const ALL: [SortKey; 4] = [SortKey::Name, SortKey::Size, SortKey::Modified, SortKey::Kind];
    pub fn key(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Size => "size",
            SortKey::Modified => "modified",
            SortKey::Kind => "type",
        }
    }
    pub fn from_key(s: &str) -> Self {
        match s {
            "size" => SortKey::Size,
            "modified" => SortKey::Modified,
            "type" => SortKey::Kind,
            _ => SortKey::Name,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            SortKey::Name => "Name",
            SortKey::Size => "Size",
            SortKey::Modified => "Modified",
            SortKey::Kind => "Type",
        }
    }
}

pub fn natord(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                if x.is_ascii_digit() && y.is_ascii_digit() {
                    let mut na = 0u128;
                    while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                        na = na.saturating_mul(10).saturating_add(c as u128 - 48);
                        ai.next();
                    }
                    let mut nb = 0u128;
                    while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                        nb = nb.saturating_mul(10).saturating_add(c as u128 - 48);
                        bi.next();
                    }
                    if na != nb {
                        return na.cmp(&nb);
                    }
                } else {
                    let lx = x.to_lowercase().next().unwrap_or(x);
                    let ly = y.to_lowercase().next().unwrap_or(y);
                    if lx != ly {
                        return lx.cmp(&ly);
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

pub fn sort_entries(v: &mut [usize], entries: &[Entry], key: SortKey, asc: bool) {
    v.sort_by(|&i, &j| {
        let (a, b) = (&entries[i], &entries[j]);
        if a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir); // folders first
        }
        let o = match key {
            SortKey::Name => natord(&a.name, &b.name),
            SortKey::Size => a.size.cmp(&b.size).then_with(|| natord(&a.name, &b.name)),
            SortKey::Modified => a.modified.cmp(&b.modified).then_with(|| natord(&a.name, &b.name)),
            SortKey::Kind => a.ext.cmp(&b.ext).then_with(|| natord(&a.name, &b.name)),
        };
        if asc {
            o
        } else {
            o.reverse()
        }
    });
}

// --------------------------------------------------------------- formatting

pub fn fmt_size(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{:.1} {}", v, U[i])
    }
}

fn local_tm(secs: i64) -> libc::tm {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = secs as libc::time_t;
    unsafe {
        libc::localtime_r(&t, &mut tm);
    }
    tm
}

pub fn fmt_time(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let tm = local_tm(secs);
    format!("{:02}.{:02}.{} {:02}:{:02}", tm.tm_mday, tm.tm_mon + 1, tm.tm_year + 1900, tm.tm_hour, tm.tm_min)
}

pub fn fmt_perms(mode: u32) -> String {
    let mut s = String::new();
    for sh in [6, 3, 0] {
        let m = (mode >> sh) & 7;
        s.push(if m & 4 != 0 { 'r' } else { '-' });
        s.push(if m & 2 != 0 { 'w' } else { '-' });
        s.push(if m & 1 != 0 { 'x' } else { '-' });
    }
    s
}

pub fn mode_of(p: &Path) -> Option<u32> {
    fs::metadata(p).ok().map(|m| m.permissions().mode() & 0o777)
}

// ------------------------------------------------------------------- places

pub struct Place {
    pub name: String,
    pub path: PathBuf,
    pub glyph: &'static str,
    pub usage: Option<(u64, u64)>, // (total, free)
}

pub fn home() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

pub fn trash_base() -> PathBuf {
    env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("Trash")
}

pub fn user_places() -> Vec<Place> {
    let h = home();
    let mut dirs = std::collections::HashMap::new();
    if let Ok(s) = fs::read_to_string(h.join(".config/user-dirs.dirs")) {
        for l in s.lines() {
            if let Some((k, v)) = l.split_once('=') {
                let v = v.trim().trim_matches('"').replace("$HOME", &h.to_string_lossy());
                dirs.insert(k.trim().to_owned(), PathBuf::from(v));
            }
        }
    }
    let get = |key: &str, fallback: &str| dirs.get(key).cloned().unwrap_or_else(|| h.join(fallback));
    let mut v = vec![Place { name: "Home".into(), path: h.clone(), glyph: "🏠", usage: None }];
    for (name, key, fb, glyph) in [
        ("Desktop", "XDG_DESKTOP_DIR", "Desktop", "🖥"),
        ("Documents", "XDG_DOCUMENTS_DIR", "Documents", "📄"),
        ("Downloads", "XDG_DOWNLOAD_DIR", "Downloads", "⬇"),
        ("Pictures", "XDG_PICTURES_DIR", "Pictures", "🖼"),
        ("Music", "XDG_MUSIC_DIR", "Music", "🎵"),
        ("Videos", "XDG_VIDEOS_DIR", "Videos", "🎬"),
    ] {
        let p = get(key, fb);
        if p.is_dir() && p != h {
            v.push(Place { name: name.into(), path: p, glyph, usage: None });
        }
    }
    v.push(Place { name: "Trash".into(), path: trash_base().join("files"), glyph: "🗑", usage: None });
    v
}

pub fn disk_usage(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let fr = s.f_frsize as u64;
    Some((s.f_blocks as u64 * fr, s.f_bavail as u64 * fr))
}

pub fn mounts() -> Vec<Place> {
    let mut v: Vec<Place> = Vec::new();
    let Ok(s) = fs::read_to_string("/proc/mounts") else { return v };
    for l in s.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 3 || !f[0].starts_with("/dev/") || f[0].starts_with("/dev/loop") {
            continue;
        }
        let mp = f[1].replace("\\040", " ");
        if mp.starts_with("/boot") || mp.starts_with("/var/lib/snapd") || v.iter().any(|p| p.path == Path::new(&mp)) {
            continue;
        }
        let path = PathBuf::from(&mp);
        let name = if mp == "/" {
            "Root".to_owned()
        } else {
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(mp.clone())
        };
        v.push(Place { name, usage: disk_usage(&path), path, glyph: "💾" });
    }
    v
}

// --------------------------------------------------------------------- jobs

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Copy,
    Move,
    Trash,
    Delete,
    Compress,
}

pub struct Job {
    pub label: String,
    pub op: Op,
    pub done: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
    pub rx: Receiver<Result<usize, String>>,
    pub target: Option<PathBuf>,
}

impl Job {
    pub fn progress(&self) -> f32 {
        let t = self.total.load(AO::Relaxed).max(1) as f32;
        (self.done.load(AO::Relaxed) as f32 / t).clamp(0.0, 1.0)
    }
}

pub fn unique_path(p: &Path) -> PathBuf {
    if fs::symlink_metadata(p).is_err() {
        return p.to_path_buf();
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let dir = p.parent().unwrap_or(Path::new("/"));
    for n in 1.. {
        let c = dir.join(format!("{stem} ({n}){ext}"));
        if fs::symlink_metadata(&c).is_err() {
            return c;
        }
    }
    unreachable!()
}

fn tree_size(p: &Path) -> u64 {
    let Ok(md) = fs::symlink_metadata(p) else { return 0 };
    if md.is_dir() {
        fs::read_dir(p).map(|rd| rd.flatten().map(|e| tree_size(&e.path())).sum()).unwrap_or(0)
    } else {
        md.len()
    }
}

fn copy_file(src: &Path, dst: &Path, done: &AtomicU64) -> io::Result<()> {
    let mut r = fs::File::open(src)?;
    let mut w = fs::File::create(dst)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        w.write_all(&buf[..n])?;
        done.fetch_add(n as u64, AO::Relaxed);
    }
    let _ = fs::set_permissions(dst, r.metadata()?.permissions());
    Ok(())
}

fn copy_tree(src: &Path, dst: &Path, done: &AtomicU64) -> io::Result<()> {
    let md = fs::symlink_metadata(src)?;
    if md.file_type().is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(src)?, dst)
    } else if md.is_dir() {
        fs::create_dir(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_tree(&e.path(), &dst.join(e.file_name()), done)?;
        }
        let _ = fs::set_permissions(dst, md.permissions());
        Ok(())
    } else {
        copy_file(src, dst, done)
    }
}

fn remove_tree(p: &Path) -> io::Result<()> {
    let md = fs::symlink_metadata(p)?;
    if md.is_dir() {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    }
}

fn pct_encode(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::new();
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

fn trash_one(src: &Path, done: &AtomicU64) -> io::Result<()> {
    let base = trash_base();
    fs::create_dir_all(base.join("files"))?;
    fs::create_dir_all(base.join("info"))?;
    let abs = if src.is_absolute() { src.to_path_buf() } else { env::current_dir()?.join(src) };
    let name = src.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let target = unique_path(&base.join("files").join(name));
    let tname = target.file_name().unwrap().to_string_lossy().into_owned();
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let tm = local_tm(secs);
    let info = format!(
        "[Trash Info]\nPath={}\nDeletionDate={:04}-{:02}-{:02}T{:02}:{:02}:{:02}\n",
        pct_encode(&abs),
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    );
    fs::write(base.join("info").join(format!("{tname}.trashinfo")), info)?;
    if fs::rename(src, &target).is_err() {
        copy_tree(src, &target, done)?;
        remove_tree(src)?;
    }
    Ok(())
}

pub fn spawn_job(op: Op, srcs: Vec<PathBuf>, dest: Option<PathBuf>, ctx: egui::Context) -> Job {
    let (tx, rx) = channel();
    let done = Arc::new(AtomicU64::new(0));
    let total = Arc::new(AtomicU64::new(1));
    let label = match op {
        Op::Copy => format!("Copying {} item(s)", srcs.len()),
        Op::Move => format!("Moving {} item(s)", srcs.len()),
        Op::Trash => format!("Moving {} item(s) to trash", srcs.len()),
        Op::Delete => format!("Deleting {} item(s)", srcs.len()),
        Op::Compress => String::new(),
    };
    let (d2, t2) = (done.clone(), total.clone());
    std::thread::spawn(move || {
        let run = || -> Result<usize, String> {
            match op {
                Op::Copy | Op::Move => t2.store(srcs.iter().map(|s| tree_size(s)).sum::<u64>().max(1), AO::Relaxed),
                _ => t2.store(srcs.len() as u64, AO::Relaxed),
            }
            let mut n = 0;
            for s in &srcs {
                let err = |e: io::Error| format!("{}: {e}", s.display());
                let fname = s.file_name().ok_or("invalid path")?;
                match op {
                    Op::Copy | Op::Move => {
                        let d = dest.as_ref().ok_or("no destination")?;
                        if d.starts_with(s) {
                            return Err(format!("Cannot put “{}” into itself", s.display()));
                        }
                        if op == Op::Move && s.parent() == Some(d.as_path()) {
                            continue;
                        }
                        let target = unique_path(&d.join(fname));
                        if op == Op::Copy {
                            copy_tree(s, &target, &d2).map_err(err)?;
                        } else if fs::rename(s, &target).is_ok() {
                            d2.fetch_add(tree_size(&target), AO::Relaxed);
                        } else {
                            copy_tree(s, &target, &d2).map_err(err)?;
                            remove_tree(s).map_err(err)?;
                        }
                    }
                    Op::Trash => {
                        trash_one(s, &d2).map_err(err)?;
                        d2.fetch_add(1, AO::Relaxed);
                    }
                    Op::Delete => {
                        remove_tree(s).map_err(err)?;
                        d2.fetch_add(1, AO::Relaxed);
                    }
                    Op::Compress => {}
                }
                n += 1;
            }
            Ok(n)
        };
        let _ = tx.send(run());
        ctx.request_repaint();
    });
    Job { label, op, done, total, rx, target: None }
}

pub fn open_external(p: &Path) {
    use std::process::{Command, Stdio};
    if let Ok(mut c) = Command::new("xdg-open").arg(p).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        std::thread::spawn(move || {
            let _ = c.wait();
        });
    }
}
