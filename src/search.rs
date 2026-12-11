//! Recursive background search: names (words / exact phrase / wildcard / regex),
//! file contents with a matching-line snippet, type / extension / size / date
//! filters, text operators (`ext:png size:>5mb modified:7d path:docs -skip`).
//! Streams results in batches; cancelled by dropping the handle.

use crate::fsx::{self, Entry, Kind};
use eframe::egui;
use regex::{Regex, RegexBuilder};
use std::{
    borrow::Cow,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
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
    pub fn secs(self) -> Option<u64> {
        match self {
            Age::Any => None,
            Age::Day => Some(86_400),
            Age::Week => Some(7 * 86_400),
            Age::Month => Some(30 * 86_400),
            Age::Year => Some(365 * 86_400),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DateField {
    Modified,
    Created,
    Accessed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Match {
    Words,
    Exact,
    Wildcard,
    Regex,
}

#[derive(Clone)]
pub struct Query {
    pub rest: String,
    pub tokens: Vec<String>,
    pub exclude: Vec<String>,
    pub path_has: Vec<String>,
    pub root: PathBuf,
    pub recursive: bool,
    pub kinds: Vec<Kind>,
    pub exts: Vec<String>,
    pub within: Option<Duration>,
    pub field: DateField,
    pub from: Option<SystemTime>,
    pub to: Option<SystemTime>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub mode: Match,
    pub case: bool,
    pub contents: bool,
    pub hidden: bool,
    pub skip_dirs: bool,
    pub max_content: u64,
}

impl Query {
    pub fn new(root: PathBuf) -> Self {
        Self {
            rest: String::new(),
            tokens: vec![],
            exclude: vec![],
            path_has: vec![],
            root,
            recursive: true,
            kinds: vec![],
            exts: vec![],
            within: None,
            field: DateField::Modified,
            from: None,
            to: None,
            min_size: None,
            max_size: None,
            mode: Match::Words,
            case: false,
            contents: false,
            hidden: false,
            skip_dirs: true,
            max_content: 4 * 1024 * 1024,
        }
    }

    /// false = nothing to look for (leave search mode)
    pub fn has_criteria(&self) -> bool {
        !self.rest.is_empty()
            || !self.tokens.is_empty()
            || !self.exclude.is_empty()
            || !self.path_has.is_empty()
            || !self.kinds.is_empty()
            || !self.exts.is_empty()
            || self.within.is_some()
            || self.from.is_some()
            || self.to.is_some()
            || self.min_size.is_some()
            || self.max_size.is_some()
    }
}

// ------------------------------------------------------------------ parsing

pub fn parse_size(s: &str) -> Option<u64> {
    let s = s.trim().to_lowercase().replace(' ', "");
    if s.is_empty() {
        return None;
    }
    let i = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let n: f64 = s[..i].parse().ok()?;
    let mul: f64 = match &s[i..] {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0f64.powi(4),
        _ => return None,
    };
    Some((n * mul) as u64)
}

/// "7d", "12h", "2w", "3m" (months), "1y"
pub fn parse_within(s: &str) -> Option<Duration> {
    let s = s.trim().to_lowercase();
    if s.len() < 2 {
        return None;
    }
    let (n, u) = s.split_at(s.len() - 1);
    let n: u64 = n.parse().ok()?;
    let secs = match u {
        "h" => 3600,
        "d" => 86_400,
        "w" => 7 * 86_400,
        "m" => 30 * 86_400,
        "y" => 365 * 86_400,
        _ => return None,
    };
    Some(Duration::from_secs(n * secs))
}

/// "YYYY-MM-DD" (also DD.MM.YYYY) in local time; `end` = end of that day
pub fn parse_date(s: &str, end: bool) -> Option<SystemTime> {
    let s = s.trim();
    let (y, m, d) = if let Some((a, rest)) = s.split_once('-') {
        let (b, c) = rest.split_once('-')?;
        (a.parse::<i32>().ok()?, b.parse::<i32>().ok()?, c.parse::<i32>().ok()?)
    } else {
        let mut it = s.split('.');
        let d = it.next()?.parse::<i32>().ok()?;
        let m = it.next()?.parse::<i32>().ok()?;
        let y = it.next()?.parse::<i32>().ok()?;
        (y, m, d)
    };
    if !(1970..=2100).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = y - 1900;
    tm.tm_mon = m - 1;
    tm.tm_mday = d;
    tm.tm_isdst = -1;
    if end {
        tm.tm_hour = 23;
        tm.tm_min = 59;
        tm.tm_sec = 59;
    }
    let t = unsafe { libc::mktime(&mut tm) };
    if t < 0 {
        return None;
    }
    Some(UNIX_EPOCH + Duration::from_secs(t as u64))
}

pub fn kind_from_name(s: &str) -> Option<Kind> {
    Some(match s.to_lowercase().as_str() {
        "folder" | "dir" | "directory" | "folders" => Kind::Folder,
        "image" | "images" | "img" | "picture" => Kind::Image,
        "audio" | "music" | "sound" => Kind::Audio,
        "video" | "videos" | "movie" => Kind::Video,
        "archive" | "archives" | "zip" => Kind::Archive,
        "code" | "source" | "script" => Kind::Code,
        "doc" | "docs" | "document" | "documents" | "text" => Kind::Doc,
        "pdf" => Kind::Pdf,
        _ => return None,
    })
}

fn tokenize(s: &str) -> Vec<(String, bool)> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut inq = false;
    for c in s.chars() {
        match c {
            '"' => {
                if inq {
                    if !cur.is_empty() {
                        out.push((std::mem::take(&mut cur), true));
                    }
                    inq = false;
                } else {
                    if !cur.is_empty() {
                        out.push((std::mem::take(&mut cur), false));
                    }
                    inq = true;
                }
            }
            c if c.is_whitespace() && !inq => {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), false));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push((cur, false));
    }
    out
}

/// Pull `key:value` operators and `-exclusions` out of the text; the rest is the name/content query.
pub fn apply_operators(text: &str, q: &mut Query) {
    let text = text.trim();
    if q.mode == Match::Regex {
        q.rest = text.to_owned();
        return;
    }
    let mut raw: Vec<String> = vec![];
    let mut tokens: Vec<String> = vec![];
    for (tok, quoted) in tokenize(text) {
        if !quoted {
            if let Some((k, v)) = tok.split_once(':') {
                let v = v.trim();
                let handled = match k.to_lowercase().as_str() {
                    "ext" | "e" => {
                        q.exts.extend(v.split(',').map(|e| e.trim().trim_start_matches('.').to_lowercase()).filter(|e| !e.is_empty()));
                        true
                    }
                    "type" | "kind" | "t" => {
                        let ks: Vec<Kind> = v.split(',').filter_map(kind_from_name).collect();
                        q.kinds.extend(ks);
                        true
                    }
                    "size" | "s" => {
                        if let Some(r) = v.strip_prefix('>') {
                            q.min_size = parse_size(r).or(q.min_size);
                        } else if let Some(r) = v.strip_prefix('<') {
                            q.max_size = parse_size(r).or(q.max_size);
                        } else if let Some((a, b)) = v.split_once("..") {
                            q.min_size = parse_size(a).or(q.min_size);
                            q.max_size = parse_size(b).or(q.max_size);
                        } else if let Some(n) = parse_size(v.trim_start_matches('=')) {
                            q.min_size = Some(n);
                            q.max_size = Some(n);
                        }
                        true
                    }
                    "modified" | "mod" | "m" | "newer" => {
                        if let Some(d) = parse_within(v) {
                            q.within = Some(d);
                        }
                        true
                    }
                    "path" | "in" | "p" => {
                        if !v.is_empty() {
                            q.path_has.push(v.to_lowercase());
                        }
                        true
                    }
                    _ => false,
                };
                if handled {
                    continue;
                }
            }
            if q.mode == Match::Words && tok.len() > 1 && tok.starts_with('-') {
                q.exclude.push(if q.case { tok[1..].to_owned() } else { tok[1..].to_lowercase() });
                continue;
            }
        }
        let t = if q.case { tok.clone() } else { tok.to_lowercase() };
        tokens.push(t);
        raw.push(tok);
    }
    q.tokens = tokens;
    q.rest = raw.join(" ");
}

// ----------------------------------------------------------------- matching

enum Matcher {
    All,
    Words(Vec<String>),
    Exact(String),
    Glob(Vec<char>, Vec<String>),
    Re(Regex),
}

fn glob_match(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn build_matcher(q: &Query) -> Result<Matcher, String> {
    match q.mode {
        Match::Words => Ok(if q.tokens.is_empty() { Matcher::All } else { Matcher::Words(q.tokens.clone()) }),
        Match::Exact => Ok(if q.rest.is_empty() { Matcher::All } else { Matcher::Exact(if q.case { q.rest.clone() } else { q.rest.to_lowercase() }) }),
        Match::Wildcard => {
            if q.rest.is_empty() {
                return Ok(Matcher::All);
            }
            let mut pat = if q.case { q.rest.clone() } else { q.rest.to_lowercase() };
            let segs: Vec<String> = pat.split(['*', '?']).filter(|s| !s.is_empty()).map(|s| s.to_owned()).collect();
            if !pat.contains(['*', '?']) {
                pat = format!("*{pat}*");
            }
            Ok(Matcher::Glob(pat.chars().collect(), segs))
        }
        Match::Regex => {
            if q.rest.is_empty() {
                return Ok(Matcher::All);
            }
            RegexBuilder::new(&q.rest).case_insensitive(!q.case).build().map(Matcher::Re).map_err(|e| {
                let m = e.to_string();
                format!("Invalid regex: {}", m.lines().last().unwrap_or("syntax error").trim())
            })
        }
    }
}

pub fn validate(q: &Query) -> Result<(), String> {
    build_matcher(q).map(|_| ())
}

impl Matcher {
    fn name_hit(&self, name: &str, case: bool) -> bool {
        let n: Cow<str> = if case { Cow::Borrowed(name) } else { Cow::Owned(name.to_lowercase()) };
        match self {
            Matcher::All => true,
            Matcher::Words(t) => t.iter().all(|w| n.contains(w.as_str())),
            Matcher::Exact(s) => n.contains(s.as_str()),
            Matcher::Glob(p, _) => glob_match(p, &n.chars().collect::<Vec<_>>()),
            Matcher::Re(r) => r.is_match(name),
        }
    }

    fn content_words(&self) -> Option<&[String]> {
        match self {
            Matcher::Words(t) => Some(t),
            Matcher::Glob(_, segs) if !segs.is_empty() => Some(segs),
            _ => None,
        }
    }

    /// first matching line as "L12: text"
    fn content_hit(&self, text: &str, case: bool) -> Option<String> {
        let fmt = |ln: usize, line: &str| {
            let t = line.trim();
            let t: String = t.chars().take(120).collect();
            format!("L{}: {}", ln + 1, t)
        };
        if let Matcher::Exact(s) = self {
            for (i, line) in text.lines().enumerate() {
                let l: Cow<str> = if case { Cow::Borrowed(line) } else { Cow::Owned(line.to_lowercase()) };
                if l.contains(s.as_str()) {
                    return Some(fmt(i, line));
                }
            }
            return None;
        }
        if let Matcher::Re(r) = self {
            for (i, line) in text.lines().enumerate() {
                if r.is_match(line) {
                    return Some(fmt(i, line));
                }
            }
            return None;
        }
        let words = self.content_words()?;
        let mut found = vec![false; words.len()];
        let mut snip = None;
        for (i, line) in text.lines().enumerate() {
            let l: Cow<str> = if case { Cow::Borrowed(line) } else { Cow::Owned(line.to_lowercase()) };
            for (k, w) in words.iter().enumerate() {
                if !found[k] && l.contains(w.as_str()) {
                    found[k] = true;
                    if snip.is_none() {
                        snip = Some(fmt(i, line));
                    }
                }
            }
            if found.iter().all(|f| *f) {
                break;
            }
        }
        if found.iter().all(|f| *f) {
            snip
        } else {
            None
        }
    }
}

fn read_text(p: &Path, max: u64) -> Option<String> {
    let md = fs::metadata(p).ok()?;
    if !md.is_file() || md.len() == 0 || md.len() > max {
        return None;
    }
    let mut buf = Vec::with_capacity(md.len() as usize);
    fs::File::open(p).ok()?.read_to_end(&mut buf).ok()?;
    if buf[..buf.len().min(4096)].contains(&0) {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

// ------------------------------------------------------------------- engine

pub struct Hit {
    pub entry: Entry,
    pub snippet: Option<String>,
}

pub enum Msg {
    Batch(Vec<Hit>, u64),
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

const SKIP_DIRS: [&str; 9] = [".git", ".hg", ".svn", "node_modules", "target", "__pycache__", ".cache", "venv", ".venv"];

fn pseudo_fs(p: &Path) -> bool {
    matches!(p.to_str(), Some("/proc" | "/sys" | "/dev" | "/run" | "/lost+found"))
}

pub fn spawn(q: Query, ctx: egui::Context) -> Handle {
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    std::thread::spawn(move || {
        let Ok(matcher) = build_matcher(&q) else {
            let _ = tx.send(Msg::Done(0, false));
            return;
        };
        let now = SystemTime::now();
        let want_content = q.contents && !matches!(matcher, Matcher::All);
        let mut stack = vec![q.root.clone()];
        let (mut scanned, mut found) = (0u64, 0usize);
        let mut batch: Vec<Hit> = Vec::new();
        let mut last = Instant::now();
        let flush = |batch: &mut Vec<Hit>, scanned: u64, last: &mut Instant| {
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
                if is_dir && q.recursive && !pseudo_fs(&path) && !(q.skip_dirs && SKIP_DIRS.contains(&name.as_str())) {
                    stack.push(path.clone());
                }
                // cheap filters first: type / extension, path, exclusions
                let ext = if is_dir { String::new() } else { Path::new(&name).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() };
                if !q.kinds.is_empty() || !q.exts.is_empty() {
                    let kind = if is_dir { Kind::Folder } else { fsx::kind_of(&ext) };
                    if !(q.kinds.contains(&kind) || (!is_dir && q.exts.contains(&ext))) {
                        continue;
                    }
                }
                if !q.path_has.is_empty() {
                    let pl = path.to_string_lossy().to_lowercase();
                    if !q.path_has.iter().all(|p| pl.contains(p.as_str())) {
                        continue;
                    }
                }
                if !q.exclude.is_empty() {
                    let n: Cow<str> = if q.case { Cow::Borrowed(&name) } else { Cow::Owned(name.to_lowercase()) };
                    if q.exclude.iter().any(|x| n.contains(x.as_str())) {
                        continue;
                    }
                }
                let name_hit = matcher.name_hit(&name, q.case);
                if !name_hit && !(want_content && !is_dir) {
                    continue;
                }
                let ent = fsx::make_entry(&e);
                // size
                if q.min_size.is_some() || q.max_size.is_some() {
                    if is_dir || ent.size < q.min_size.unwrap_or(0) || ent.size > q.max_size.unwrap_or(u64::MAX) {
                        continue;
                    }
                }
                // date
                if q.within.is_some() || q.from.is_some() || q.to.is_some() {
                    let t = match q.field {
                        DateField::Modified => ent.modified,
                        DateField::Created => fs::metadata(&path).ok().and_then(|m| m.created().ok()),
                        DateField::Accessed => fs::metadata(&path).ok().and_then(|m| m.accessed().ok()),
                    };
                    let Some(t) = t else { continue };
                    if let Some(w) = q.within {
                        if now.duration_since(t).map(|d| d > w).unwrap_or(false) {
                            continue;
                        }
                    }
                    if q.from.map(|f| t < f).unwrap_or(false) || q.to.map(|u| t > u).unwrap_or(false) {
                        continue;
                    }
                }
                let mut snippet = None;
                if !name_hit {
                    if ent.size == 0 || ent.size > q.max_content {
                        continue;
                    }
                    let Some(text) = read_text(&path, q.max_content) else { continue };
                    snippet = matcher.content_hit(&text, q.case);
                    if snippet.is_none() {
                        continue;
                    }
                }
                batch.push(Hit { entry: ent, snippet });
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
