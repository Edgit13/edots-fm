//! Single-instance + control socket for the bar / keybinds.
//!
//! Socket: `$XDG_RUNTIME_DIR/edots-fm.sock`, one text command per line:
//!   open <path>   navigate the current tab
//!   tab <path>    open <path> in a new tab
//!   pin <path>    pin / unpin a folder or file in the sidebar
//!   theme         re-read the Edots theme now
//!   focus         raise the window
//! Example: `echo "tab $HOME/Downloads" | socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/edots-fm.sock`

use eframe::egui;
use std::{
    env,
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    sync::mpsc::{channel, Receiver},
};

pub enum Msg {
    Open(PathBuf),
    Tab(PathBuf),
    Pin(PathBuf),
    Theme,
    Focus,
}

fn sock_path() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp")).join("edots-fm.sock")
}

/// If another instance is running, hand it the request and return true.
pub fn forward(arg: Option<&str>) -> bool {
    let Ok(mut s) = UnixStream::connect(sock_path()) else { return false };
    let line = match arg {
        Some(p) => format!("tab {p}\nfocus\n"),
        None => "focus\n".to_owned(),
    };
    s.write_all(line.as_bytes()).is_ok()
}

pub fn listen(ctx: egui::Context) -> Receiver<Msg> {
    let (tx, rx) = channel();
    let path = sock_path();
    let _ = std::fs::remove_file(&path);
    if let Ok(l) = UnixListener::bind(&path) {
        std::thread::spawn(move || {
            for conn in l.incoming().flatten() {
                for line in BufReader::new(conn).lines().map_while(Result::ok) {
                    let (cmd, arg) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    let m = match cmd {
                        "open" => Msg::Open(PathBuf::from(arg)),
                        "tab" => Msg::Tab(PathBuf::from(arg)),
                        "pin" => Msg::Pin(PathBuf::from(arg)),
                        "theme" => Msg::Theme,
                        "focus" => Msg::Focus,
                        _ => continue,
                    };
                    let _ = tx.send(m);
                    ctx.request_repaint();
                }
            }
        });
    }
    rx
}

pub fn cleanup() {
    let _ = std::fs::remove_file(sock_path());
}
