//! Create archives (like Nautilus / File Roller): .zip, .tar.gz, .tar.xz, .tar.zst,
//! .tar.bz2, .tar, .7z — with compression level, optional password and 7z volume splitting.
//!
//! * zip (deflate, AES-256 password), tar and tar.gz are written natively (no external tools)
//! * tar.xz / tar.zst / tar.bz2 use `tar` + `xz` / `zstd` / `bzip2`
//! * 7z uses `7zz` / `7z` / `7za`; the password goes to the tool via stdin (not visible in `ps`)
//! * legacy ZipCrypto zips (open in Windows Explorer) use the `zip` tool and `-P`, which
//!   IS visible to other local users while it runs — the UI says so.

use crate::fsx::{self, Job, Op};
use eframe::egui;
use std::{
    fs,
    io::{self, BufWriter, Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::channel,
        Arc,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fmt {
    Zip,
    TarGz,
    TarXz,
    TarZst,
    TarBz2,
    SevenZ,
    Tar,
}

impl Fmt {
    pub const ALL: [Fmt; 7] = [Fmt::Zip, Fmt::TarGz, Fmt::TarXz, Fmt::TarZst, Fmt::TarBz2, Fmt::SevenZ, Fmt::Tar];
    pub fn ext(self) -> &'static str {
        match self {
            Fmt::Zip => ".zip",
            Fmt::TarGz => ".tar.gz",
            Fmt::TarXz => ".tar.xz",
            Fmt::TarZst => ".tar.zst",
            Fmt::TarBz2 => ".tar.bz2",
            Fmt::SevenZ => ".7z",
            Fmt::Tar => ".tar",
        }
    }
    pub fn has_password(self) -> bool {
        matches!(self, Fmt::Zip | Fmt::SevenZ)
    }
    pub fn has_level(self) -> bool {
        self != Fmt::Tar
    }
    pub fn can_split(self) -> bool {
        self == Fmt::SevenZ
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Fast,
    Normal,
    Best,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ZipEnc {
    Aes256,
    /// legacy "ZipCrypto": weak, but opens everywhere (Windows Explorer, Android…)
    Legacy,
}

#[derive(Clone)]
pub struct Spec {
    pub items: Vec<PathBuf>,
    pub out: PathBuf,
    pub fmt: Fmt,
    pub level: Level,
    pub password: String,
    pub zip_enc: ZipEnc,
    pub encrypt_names: bool,
    pub split_mb: Option<u64>,
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

fn seven_zip() -> Option<PathBuf> {
    ["7zz", "7z", "7za"].iter().find_map(|n| which(n))
}

/// Can this combination be produced on this machine? Err = what to install.
pub fn check(fmt: Fmt, enc: ZipEnc, password: bool) -> Result<(), String> {
    let need = |tool: &str| which(tool).map(|_| ()).ok_or_else(|| format!("“{tool}” was not found — install it to create this format"));
    match fmt {
        Fmt::Zip => {
            if password && enc == ZipEnc::Legacy {
                need("zip")
            } else {
                Ok(())
            }
        }
        Fmt::Tar | Fmt::TarGz => Ok(()),
        Fmt::TarXz => need("tar").and(need("xz")),
        Fmt::TarZst => need("tar").and(need("zstd")),
        Fmt::TarBz2 => need("tar").and(need("bzip2")),
        Fmt::SevenZ => seven_zip().map(|_| ()).ok_or_else(|| "7-Zip was not found — install p7zip / 7zip (7z, 7zz or 7za)".to_owned()),
    }
}

fn lvl(fmt: Fmt, l: Level) -> u32 {
    match (fmt, l) {
        (Fmt::TarZst, Level::Fast) => 1,
        (Fmt::TarZst, Level::Normal) => 3,
        (Fmt::TarZst, Level::Best) => 19,
        (Fmt::SevenZ, Level::Fast) => 1,
        (Fmt::SevenZ, Level::Normal) => 5,
        (_, Level::Fast) => 1,
        (_, Level::Normal) => 6,
        (_, Level::Best) => 9,
    }
}

fn tree_size(p: &Path) -> u64 {
    let Ok(md) = fs::symlink_metadata(p) else { return 0 };
    if md.is_dir() {
        fs::read_dir(p).map(|rd| rd.flatten().map(|e| tree_size(&e.path())).sum()).unwrap_or(0)
    } else {
        md.len()
    }
}

fn sorted_children(p: &Path) -> io::Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = fs::read_dir(p)?.flatten().map(|e| e.path()).collect();
    v.sort();
    Ok(v)
}

fn name_of(p: &Path) -> Result<String, String> {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| format!("invalid path: {}", p.display()))
}

struct Counting<'a, R> {
    inner: R,
    done: &'a AtomicU64,
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.done.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

fn ctx_err(p: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", p.display())
}

// ------------------------------------------------------------------ zip (native)

fn add_zip<W: Write + io::Seek>(zw: &mut zip::ZipWriter<W>, path: &Path, name: &str, spec: &Spec, done: &AtomicU64) -> Result<(), String> {
    use zip::{write::SimpleFileOptions, AesMode, CompressionMethod};
    let md = fs::symlink_metadata(path).map_err(|e| ctx_err(path, e))?;
    let mode = md.permissions().mode() & 0o7777;
    let base = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(lvl(Fmt::Zip, spec.level) as i64)).unix_permissions(mode);
    let ft = md.file_type();
    if ft.is_symlink() {
        let target = fs::read_link(path).map_err(|e| ctx_err(path, e))?;
        zw.add_symlink(name, target.to_string_lossy(), base).map_err(|e| ctx_err(path, e))?;
    } else if ft.is_dir() {
        zw.add_directory(format!("{name}/"), base).map_err(|e| ctx_err(path, e))?;
        for c in sorted_children(path).map_err(|e| ctx_err(path, e))? {
            let child = format!("{name}/{}", name_of(&c)?);
            add_zip(zw, &c, &child, spec, done)?;
        }
    } else if ft.is_file() {
        let opts = base.large_file(md.len() >= 0xFFFF_FFFE);
        if spec.password.is_empty() {
            zw.start_file(name, opts).map_err(|e| ctx_err(path, e))?;
        } else {
            zw.start_file(name, opts.with_aes_encryption(AesMode::Aes256, &spec.password)).map_err(|e| ctx_err(path, e))?;
        }
        let mut f = fs::File::open(path).map_err(|e| ctx_err(path, e))?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = f.read(&mut buf).map_err(|e| ctx_err(path, e))?;
            if n == 0 {
                break;
            }
            zw.write_all(&buf[..n]).map_err(|e| ctx_err(path, e))?;
            done.fetch_add(n as u64, Ordering::Relaxed);
        }
    }
    Ok(())
}

fn write_zip(spec: &Spec, done: &AtomicU64) -> Result<(), String> {
    let f = fs::File::create(&spec.out).map_err(|e| ctx_err(&spec.out, e))?;
    let mut zw = zip::ZipWriter::new(BufWriter::new(f));
    for item in &spec.items {
        add_zip(&mut zw, item, &name_of(item)?, spec, done)?;
    }
    zw.finish().map_err(|e| ctx_err(&spec.out, e))?.flush().map_err(|e| ctx_err(&spec.out, e))
}

// ---------------------------------------------------------------- tar (native)

fn add_tar<W: Write>(b: &mut tar::Builder<W>, path: &Path, name: &str, done: &AtomicU64) -> Result<(), String> {
    let md = fs::symlink_metadata(path).map_err(|e| ctx_err(path, e))?;
    let ft = md.file_type();
    if ft.is_symlink() {
        let target = fs::read_link(path).map_err(|e| ctx_err(path, e))?;
        let mut h = tar::Header::new_gnu();
        h.set_metadata(&md);
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        b.append_link(&mut h, name, target).map_err(|e| ctx_err(path, e))?;
    } else if ft.is_dir() {
        b.append_dir(name, path).map_err(|e| ctx_err(path, e))?;
        for c in sorted_children(path).map_err(|e| ctx_err(path, e))? {
            add_tar(b, &c, &format!("{name}/{}", name_of(&c)?), done)?;
        }
    } else if ft.is_file() {
        let f = fs::File::open(path).map_err(|e| ctx_err(path, e))?;
        let mut h = tar::Header::new_gnu();
        h.set_metadata(&md);
        h.set_cksum();
        b.append_data(&mut h, name, Counting { inner: f, done }).map_err(|e| ctx_err(path, e))?;
    }
    Ok(())
}

fn write_tar<W: Write>(w: W, spec: &Spec, done: &AtomicU64) -> Result<W, String> {
    let mut b = tar::Builder::new(w);
    b.follow_symlinks(false);
    for item in &spec.items {
        add_tar(&mut b, item, &name_of(item)?, done)?;
    }
    b.into_inner().map_err(|e| ctx_err(&spec.out, e))
}

fn write_tar_native(spec: &Spec, done: &AtomicU64) -> Result<(), String> {
    let f = BufWriter::new(fs::File::create(&spec.out).map_err(|e| ctx_err(&spec.out, e))?);
    if spec.fmt == Fmt::TarGz {
        let enc = flate2::write::GzEncoder::new(f, flate2::Compression::new(lvl(Fmt::TarGz, spec.level)));
        let enc = write_tar(enc, spec, done)?;
        enc.finish().map_err(|e| ctx_err(&spec.out, e))?.flush().map_err(|e| ctx_err(&spec.out, e))
    } else {
        write_tar(f, spec, done)?.flush().map_err(|e| ctx_err(&spec.out, e))
    }
}

// ------------------------------------------------------------ external tools

fn run_cmd(mut cmd: Command, stdin: Option<String>, ok_codes: &[i32]) -> Result<(), String> {
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("cannot start {:?}: {e}", cmd.get_program()))?;
    if let Some(data) = stdin {
        if let Some(mut si) = child.stdin.take() {
            let _ = si.write_all(data.as_bytes());
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let code = out.status.code().unwrap_or(-1);
    if ok_codes.contains(&code) {
        return Ok(());
    }
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
    let last = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).last().unwrap_or("unknown error");
    Err(format!("{:?} failed: {last}", cmd.get_program()))
}

fn common_parent(items: &[PathBuf]) -> Result<PathBuf, String> {
    let parent = items[0].parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("/"));
    if items.iter().any(|i| i.parent() != Some(parent.as_path())) {
        return Err("This format needs all items to be in the same folder".into());
    }
    Ok(parent)
}

fn write_tar_external(spec: &Spec) -> Result<(), String> {
    let l = lvl(spec.fmt, spec.level);
    let prog = match spec.fmt {
        Fmt::TarXz => format!("xz -T0 -{l}"),
        Fmt::TarZst => format!("zstd -T0 -{l}"),
        _ => format!("bzip2 -{l}"),
    };
    let mut cmd = Command::new("tar");
    cmd.args(["-I", &prog, "-cf"]).arg(&spec.out);
    for item in &spec.items {
        let parent = item.parent().unwrap_or(Path::new("/"));
        let n = name_of(item)?;
        // no `--` here: it would also swallow the next `-C`; protect names that look like options instead
        cmd.arg("-C").arg(parent).arg(if n.starts_with('-') { format!("./{n}") } else { n });
    }
    run_cmd(cmd, None, &[0])
}

fn write_7z(spec: &Spec) -> Result<(), String> {
    let bin = seven_zip().ok_or("7-Zip was not found")?;
    let parent = common_parent(&spec.items)?;
    let mut cmd = Command::new(bin);
    cmd.current_dir(parent).args(["a", "-t7z", "-y", &format!("-mx={}", lvl(Fmt::SevenZ, spec.level))]);
    let mut stdin = None;
    if !spec.password.is_empty() {
        cmd.arg("-p");
        if spec.encrypt_names {
            cmd.arg("-mhe=on");
        }
        // asked twice (enter + verify) on stdin
        stdin = Some(format!("{0}\n{0}\n", spec.password));
    }
    if let Some(mb) = spec.split_mb {
        cmd.arg(format!("-v{mb}m"));
    }
    cmd.arg(&spec.out).arg("--");
    for item in &spec.items {
        cmd.arg(name_of(item)?);
    }
    run_cmd(cmd, stdin, &[0, 1])
}

fn write_zip_legacy(spec: &Spec) -> Result<(), String> {
    let parent = common_parent(&spec.items)?;
    let mut cmd = Command::new("zip");
    cmd.current_dir(parent).args(["-r", "-q", "-y", &format!("-{}", lvl(Fmt::Zip, spec.level)), "-P", &spec.password]).arg(&spec.out).arg("--");
    for item in &spec.items {
        cmd.arg(name_of(item)?);
    }
    run_cmd(cmd, None, &[0])
}

// ----------------------------------------------------------------------- job

/// Path of the file the user should see afterwards (first volume when split)
pub fn result_path(spec: &Spec) -> PathBuf {
    if spec.split_mb.is_some() && spec.fmt == Fmt::SevenZ {
        let mut s = spec.out.clone().into_os_string();
        s.push(".001");
        PathBuf::from(s)
    } else {
        spec.out.clone()
    }
}

fn remove_partial(spec: &Spec) {
    let _ = fs::remove_file(&spec.out);
    if spec.split_mb.is_some() {
        for n in 1..=999 {
            let mut s = spec.out.clone().into_os_string();
            s.push(format!(".{n:03}"));
            if fs::remove_file(PathBuf::from(s)).is_err() {
                break;
            }
        }
    }
}

pub fn spawn(spec: Spec, ctx: egui::Context) -> Job {
    let (tx, rx) = channel();
    let done = Arc::new(AtomicU64::new(0));
    let total = Arc::new(AtomicU64::new(1));
    let label = format!("Compressing {} item(s) to {}", spec.items.len(), spec.fmt.ext());
    let target = Some(result_path(&spec));
    let (d2, t2) = (done.clone(), total.clone());
    std::thread::spawn(move || {
        let native = matches!(spec.fmt, Fmt::Zip | Fmt::TarGz | Fmt::Tar) && !(spec.fmt == Fmt::Zip && !spec.password.is_empty() && spec.zip_enc == ZipEnc::Legacy);
        if native {
            t2.store(spec.items.iter().map(|p| tree_size(p)).sum::<u64>().max(1), Ordering::Relaxed);
        }
        let res = match spec.fmt {
            Fmt::Zip if !spec.password.is_empty() && spec.zip_enc == ZipEnc::Legacy => write_zip_legacy(&spec),
            Fmt::Zip => write_zip(&spec, &d2),
            Fmt::TarGz | Fmt::Tar => write_tar_native(&spec, &d2),
            Fmt::TarXz | Fmt::TarZst | Fmt::TarBz2 => write_tar_external(&spec),
            Fmt::SevenZ => write_7z(&spec),
        };
        let res = match res {
            Ok(()) => {
                d2.store(t2.load(Ordering::Relaxed), Ordering::Relaxed);
                Ok(spec.items.len())
            }
            Err(e) => {
                remove_partial(&spec);
                Err(e)
            }
        };
        let _ = tx.send(res);
        ctx.request_repaint();
    });
    Job { label, op: Op::Compress, done, total, rx, target }
}

#[allow(dead_code)]
fn _keep(_: &fsx::Entry) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn make_tree(root: &Path) -> Vec<PathBuf> {
        let d = root.join("proj");
        fs::create_dir_all(d.join("sub/deeper")).unwrap();
        fs::write(d.join("a.txt"), "hello compress\n".repeat(2000)).unwrap();
        fs::write(d.join("sub/b.bin"), vec![7u8; 100_000]).unwrap();
        fs::write(d.join("sub/deeper/ünï.txt"), "кирилиця").unwrap();
        std::os::unix::fs::symlink("a.txt", d.join("link")).unwrap();
        let f = root.join("single.txt");
        fs::write(&f, "single file").unwrap();
        vec![d, f]
    }

    fn run(spec: Spec) -> Result<(), String> {
        let job = spawn(spec, egui::Context::default());
        job.rx.recv().unwrap().map(|_| ())
    }

    fn base(items: &[PathBuf], out: PathBuf, fmt: Fmt) -> Spec {
        Spec { items: items.to_vec(), out, fmt, level: Level::Normal, password: String::new(), zip_enc: ZipEnc::Aes256, encrypt_names: true, split_mb: None }
    }

    fn sh(cmd: &str) -> (bool, String) {
        let o = Command::new("sh").arg("-c").arg(cmd).output().unwrap();
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    }

    #[test]
    #[ignore = "needs unzip, 7z, tar, xz, zstd and bzip2 installed; run with --ignored"]
    fn all_formats() {
        let root = std::env::temp_dir().join(format!("edots-comp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let items = make_tree(&root);
        let o = |n: &str| root.join(n);

        for (fmt, name, list) in [
            (Fmt::Zip, "t.zip", "unzip -l"),
            (Fmt::TarGz, "t.tar.gz", "tar -tzf"),
            (Fmt::Tar, "t.tar", "tar -tf"),
            (Fmt::TarXz, "t.tar.xz", "tar -tJf"),
            (Fmt::TarZst, "t.tar.zst", "tar --zstd -tf"),
            (Fmt::TarBz2, "t.tar.bz2", "tar -tjf"),
            (Fmt::SevenZ, "t.7z", "7z l"),
        ] {
            run(base(&items, o(name), fmt)).unwrap_or_else(|e| panic!("{name}: {e}"));
            let (ok, out) = sh(&format!("{list} '{}'", o(name).display()));
            assert!(ok, "{name} list failed: {out}");
            assert!(out.contains("a.txt") && out.contains("single.txt") && out.contains("b.bin"), "{name} missing entries: {out}");
            assert!(out.contains("ünï.txt") || out.contains("\\303\\274n\\303\\257.txt"), "{name} unicode name: {out}");
            println!("OK {name}");
        }
        // zip contents roundtrip
        let (ok, out) = sh(&format!("cd '{}' && mkdir x && cd x && unzip -q ../t.zip && cmp proj/a.txt ../proj/a.txt && test -L proj/link && echo same", root.display()));
        assert!(ok && out.contains("same"), "zip roundtrip: {out}");
        // AES zip with password
        let mut s = base(&items, o("p.zip"), Fmt::Zip);
        s.password = "s3cret".into();
        run(s).unwrap();
        let (ok, out) = sh(&format!("7z t -ps3cret '{}'", o("p.zip").display()));
        assert!(ok && out.contains("Everything is Ok"), "aes zip: {out}");
        let (ok, _) = sh(&format!("7z t -pwrong '{}'", o("p.zip").display()));
        assert!(!ok, "wrong password must fail");
        // legacy ZipCrypto
        let mut s = base(&items, o("l.zip"), Fmt::Zip);
        s.password = "s3cret".into();
        s.zip_enc = ZipEnc::Legacy;
        run(s).unwrap();
        let (ok, out) = sh(&format!("unzip -t -P s3cret '{}'", o("l.zip").display()));
        assert!(ok, "legacy zip: {out}");
        // 7z password + encrypted names
        let mut s = base(&items, o("p.7z"), Fmt::SevenZ);
        s.password = "s3cret".into();
        run(s).unwrap();
        let (ok, out) = sh(&format!("7z t -ps3cret '{}'", o("p.7z").display()));
        assert!(ok && out.contains("Everything is Ok"), "7z pw: {out}");
        let (ok, _) = sh(&format!("7z l -pwrong '{}'", o("p.7z").display()));
        assert!(!ok, "7z wrong password must fail");
        // 7z split
        std::fs::write(root.join("big.bin"), (0..3_000_000u32).flat_map(|i| (i.wrapping_mul(2654435761)).to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        let mut s = base(&[root.join("big.bin")], o("s.7z"), Fmt::SevenZ);
        s.split_mb = Some(4);
        s.level = Level::Fast;
        let rp = result_path(&s);
        run(s).unwrap();
        assert!(rp.exists() && root.join("s.7z.002").exists(), "split volumes missing");
        let (ok, out) = sh(&format!("7z t '{}'", rp.display()));
        assert!(ok, "split test: {out}");
        // failure cleans up
        let mut s = base(&[root.join("nope")], o("bad.zip"), Fmt::Zip);
        s.password = String::new();
        assert!(run(s).is_err());
        assert!(!o("bad.zip").exists(), "partial archive must be removed");
        let _ = fs::remove_dir_all(&root);
    }
}
