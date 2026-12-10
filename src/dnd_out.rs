//! Drag files OUT of the window into other applications (browser, chat, other
//! file managers, ...).
//!
//! winit/egui can receive drops but cannot be a drag *source*, so on Wayland this
//! talks to the compositor directly: it shares winit's `wl_display`, runs its own
//! event queue on a worker thread (the same trick `smithay-clipboard` uses) and
//! starts a real `wl_data_device.start_drag` offering `text/uri-list`.
//!
//! X11 is not supported (`DndOut::new` returns `None` there).

use std::ffi::c_void;
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalList, GlobalListContents};
use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_compositor::WlCompositor,
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::WlDataOffer,
    wl_data_source::{self, WlDataSource},
    wl_pointer::{self, ButtonState, WlPointer},
    wl_registry::WlRegistry,
    wl_seat::{self, Capability, WlSeat},
    wl_shm::{Format, WlShm},
    wl_shm_pool::WlShmPool,
    wl_surface::WlSurface,
};
use wayland_client::{
    delegate_noop, event_created_child, Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};

enum Cmd {
    Start { paths: Vec<PathBuf>, accent: [u8; 3] },
    Quit,
}

/// Handle used from the UI thread.
pub struct DndOut {
    tx: Sender<Cmd>,
    wake: OwnedFd,
    thread: Option<JoinHandle<()>>,
}

struct SendPtr(usize);

impl DndOut {
    /// `display` / `surface` are the raw `wl_display*` / `wl_surface*` of the window.
    /// Returns `None` when the Wayland connection cannot be set up.
    ///
    /// # Safety
    /// Both pointers must be valid and outlive the returned value.
    pub unsafe fn new(display: *mut c_void, surface: *mut c_void) -> Option<Self> {
        let mut fds = [0 as RawFd; 2];
        if libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) != 0 {
            return None;
        }
        let (wake_r, wake_w) = (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]));
        let (tx, rx) = mpsc::channel();
        let (disp, surf) = (SendPtr(display as usize), SendPtr(surface as usize));
        let (ready_tx, ready_rx) = mpsc::channel::<bool>();
        let thread = thread::Builder::new()
            .name("edots-dnd-out".into())
            .spawn(move || {
                let (disp, surf) = (disp, surf);
                worker(disp.0 as *mut c_void, surf.0 as *mut c_void, rx, wake_r, ready_tx);
            })
            .ok()?;
        if !ready_rx.recv_timeout(Duration::from_secs(3)).unwrap_or(false) {
            return None;
        }
        Some(Self { tx, wake: wake_w, thread: Some(thread) })
    }

    /// Hand the files to the compositor. Must be called while the primary button
    /// is still held (the compositor validates the button serial).
    pub fn start(&self, paths: Vec<PathBuf>, accent: [u8; 3]) {
        if paths.is_empty() {
            return;
        }
        let _ = self.tx.send(Cmd::Start { paths, accent });
        self.poke();
    }

    fn poke(&self) {
        let b = 1u8;
        unsafe { libc::write(self.wake.as_raw_fd(), (&b as *const u8).cast(), 1) };
    }
}

impl Drop for DndOut {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
        self.poke();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// ------------------------------------------------------------------ payload

fn uri_encode(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => s.push(b as char),
            _ => s.push_str(&format!("%{:02X}", b)),
        }
    }
    s
}

struct Payload {
    uri_list: Vec<u8>,
    plain: Vec<u8>,
}

impl Payload {
    fn new(paths: &[PathBuf]) -> Self {
        let mut uri_list = String::new();
        let mut plain = String::new();
        for (i, p) in paths.iter().enumerate() {
            uri_list.push_str(&uri_encode(p));
            uri_list.push_str("\r\n");
            if i > 0 {
                plain.push('\n');
            }
            plain.push_str(&p.to_string_lossy());
        }
        Self { uri_list: uri_list.into_bytes(), plain: plain.into_bytes() }
    }
}

// --------------------------------------------------------------- drag icon

const ICON: i32 = 96;

/// Premultiplied ARGB8888 (little endian: B, G, R, A) stack-of-cards icon.
fn icon_pixels(count: usize, accent: [u8; 3]) -> Vec<u8> {
    let n = (ICON * ICON) as usize;
    let mut px = vec![[0f32; 4]; n]; // premultiplied r,g,b,a in 0..1

    // Fills a rounded rectangle with antialiased edges; `src` is premultiplied.
    let mut rrect = |x: f32, y: f32, w: f32, h: f32, r: f32, src: [f32; 4]| {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let (hx, hy) = (w / 2.0 - r, h / 2.0 - r);
        let x0 = (x.floor() as i32 - 1).max(0);
        let y0 = (y.floor() as i32 - 1).max(0);
        let x1 = ((x + w).ceil() as i32 + 1).min(ICON);
        let y1 = ((y + h).ceil() as i32 + 1).min(ICON);
        for py in y0..y1 {
            for pxx in x0..x1 {
                let (dx, dy) = ((pxx as f32 + 0.5 - cx).abs() - hx, (py as f32 + 0.5 - cy).abs() - hy);
                let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let o = &mut px[(py * ICON + pxx) as usize];
                    for k in 0..4 {
                        o[k] = src[k] * cov + o[k] * (1.0 - cov);
                    }
                }
            }
        }
    };

    let acc = [accent[0] as f32 / 255.0, accent[1] as f32 / 255.0, accent[2] as f32 / 255.0];
    let cards = count.clamp(1, 3);
    let (cw, ch) = (46.0, 58.0);
    for k in (0..cards).rev() {
        let off = 14.0 + k as f32 * 7.0;
        // border (accent) then body
        let a = if k == 0 { 1.0 } else { 0.75 };
        rrect(off, off, cw, ch, 9.0, [acc[0] * a, acc[1] * a, acc[2] * a, a]);
        let body = [0.14 * 0.96, 0.14 * 0.96, 0.17 * 0.96, 0.96];
        rrect(off + 2.0, off + 2.0, cw - 4.0, ch - 4.0, 7.0, body);
        if k == 0 {
            // text-line placeholders on the front card
            for i in 0..3 {
                let w = if i == 2 { 16.0 } else { 28.0 };
                rrect(off + 9.0, off + 14.0 + i as f32 * 11.0, w, 4.0, 2.0, [acc[0] * 0.8, acc[1] * 0.8, acc[2] * 0.8, 0.8]);
            }
        }
    }

    let mut out = Vec::with_capacity(n * 4);
    for p in px {
        out.extend_from_slice(&[
            (p[2] * 255.0 + 0.5) as u8,
            (p[1] * 255.0 + 0.5) as u8,
            (p[0] * 255.0 + 0.5) as u8,
            (p[3] * 255.0 + 0.5) as u8,
        ]);
    }
    out
}

fn memfd(data: &[u8]) -> Option<OwnedFd> {
    unsafe {
        let fd = libc::memfd_create(c"edots-fm-icon".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 {
            return None;
        }
        let owned = OwnedFd::from_raw_fd(fd);
        let mut f = File::from(owned.try_clone().ok()?);
        f.write_all(data).ok()?;
        Some(owned)
    }
}

// ------------------------------------------------------------------ worker

struct Active {
    source: WlDataSource,
    icon: Option<(WlSurface, WlBuffer)>,
    payload: std::sync::Arc<Payload>,
    since: Instant,
}

struct State {
    serial: u32,
    pointer: Option<WlPointer>,
    active: Option<Active>,
}

impl State {
    fn finish(&mut self) {
        if let Some(a) = self.active.take() {
            a.source.destroy();
            if let Some((s, b)) = a.icon {
                s.destroy();
                b.destroy();
            }
        }
    }
}

struct Globals {
    seat: WlSeat,
    manager: WlDataDeviceManager,
    manager_version: u32,
    compositor: WlCompositor,
    shm: WlShm,
}

fn worker(display: *mut c_void, surface: *mut c_void, rx: Receiver<Cmd>, wake: OwnedFd, ready: Sender<bool>) {
    let backend = unsafe { Backend::from_foreign_display(display.cast()) };
    let conn = Connection::from_backend(backend);
    let Ok((list, mut queue)) = registry_queue_init::<State>(&conn) else {
        let _ = ready.send(false);
        return;
    };
    let qh = queue.handle();
    let Some(g) = bind_globals(&list, &qh) else {
        let _ = ready.send(false);
        return;
    };
    let device = g.manager.get_data_device(&g.seat, &qh, ());
    let origin = match unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }
        .ok()
        .and_then(|id| WlSurface::from_id(&conn, id).ok())
    {
        Some(s) => s,
        None => {
            let _ = ready.send(false);
            return;
        }
    };

    let mut state = State { serial: 0, pointer: None, active: None };
    if queue.roundtrip(&mut state).is_err() {
        let _ = ready.send(false);
        return;
    }
    let _ = ready.send(true);

    loop {
        let _ = queue.dispatch_pending(&mut state);

        // Drop a stale source (e.g. a target that never answers).
        if state.active.as_ref().map(|a| a.since.elapsed() > Duration::from_secs(90)).unwrap_or(false) {
            state.finish();
        }

        let mut quit = false;
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Cmd::Quit => quit = true,
                Cmd::Start { paths, accent } => {
                    state.finish();
                    // Make sure the newest pointer button serial has arrived.
                    let _ = queue.roundtrip(&mut state);
                    start_drag(&mut state, &g, &device, &origin, &qh, &paths, accent);
                    let _ = conn.flush();
                }
            }
        }
        if quit {
            state.finish();
            let _ = conn.flush();
            return;
        }

        let _ = queue.flush();
        let Some(guard) = queue.prepare_read() else { continue };
        let timeout_ms = if state.active.is_some() { 8 } else { 250 };
        let ready = poll2(guard.connection_fd(), wake.as_fd(), timeout_ms);
        if ready.0 {
            let _ = guard.read();
        } else {
            drop(guard);
        }
        if ready.1 {
            let mut buf = [0u8; 64];
            unsafe { libc::read(wake.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        }
    }
}

fn poll2(a: BorrowedFd, b: BorrowedFd, timeout_ms: i32) -> (bool, bool) {
    let mut fds = [
        libc::pollfd { fd: a.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: b.as_raw_fd(), events: libc::POLLIN, revents: 0 },
    ];
    unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout_ms) };
    (fds[0].revents & libc::POLLIN != 0, fds[1].revents & libc::POLLIN != 0)
}

fn bind_globals(list: &GlobalList, qh: &QueueHandle<State>) -> Option<Globals> {
    let seat = list.bind::<WlSeat, _, _>(qh, 1..=5, ()).ok()?;
    let mv = list
        .contents()
        .clone_list()
        .iter()
        .find(|g| g.interface == "wl_data_device_manager")
        .map(|g| g.version.min(3))?;
    let manager = list.bind::<WlDataDeviceManager, _, _>(qh, 1..=mv, ()).ok()?;
    let compositor = list.bind::<WlCompositor, _, _>(qh, 1..=4, ()).ok()?;
    let shm = list.bind::<WlShm, _, _>(qh, 1..=1, ()).ok()?;
    Some(Globals { seat, manager, manager_version: mv, compositor, shm })
}

fn start_drag(
    st: &mut State,
    g: &Globals,
    device: &WlDataDevice,
    origin: &WlSurface,
    qh: &QueueHandle<State>,
    paths: &[PathBuf],
    accent: [u8; 3],
) {
    if st.serial == 0 {
        return;
    }
    let payload = std::sync::Arc::new(Payload::new(paths));
    let source = g.manager.create_data_source(qh, ());
    source.offer("text/uri-list".into());
    source.offer("text/plain;charset=utf-8".into());
    source.offer("text/plain".into());
    source.offer("UTF8_STRING".into());
    if g.manager_version >= 3 {
        source.set_actions(DndAction::Copy | DndAction::Move);
    }

    // Small drag icon (optional: skipped if shared memory is unavailable).
    let pixels = icon_pixels(paths.len(), accent);
    let icon = memfd(&pixels).map(|fd| {
        let pool = g.shm.create_pool(fd.as_fd(), pixels.len() as i32, qh, ());
        let buf = pool.create_buffer(0, ICON, ICON, ICON * 4, Format::Argb8888, qh, ());
        pool.destroy();
        let surf = g.compositor.create_surface(qh, ());
        surf.attach(Some(&buf), 0, 0);
        surf.commit();
        (surf, buf)
    });

    device.start_drag(Some(&source), origin, icon.as_ref().map(|i| &i.0), st.serial);
    st.active = Some(Active { source, icon, payload, since: Instant::now() });
}

// ---------------------------------------------------------------- dispatch

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlSeat, ()> for State {
    fn event(st: &mut Self, seat: &WlSeat, ev: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = ev {
            if c.contains(Capability::Pointer) {
                if st.pointer.is_none() {
                    st.pointer = Some(seat.get_pointer(qh, ()));
                }
            } else if let Some(p) = st.pointer.take() {
                if p.version() >= 3 {
                    p.release();
                }
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(st: &mut Self, _: &WlPointer, ev: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match ev {
            wl_pointer::Event::Enter { serial, .. } => st.serial = serial,
            wl_pointer::Event::Button { serial, state: WEnum::Value(ButtonState::Pressed), .. } => st.serial = serial,
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(_: &mut Self, _: &WlDataDevice, ev: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        // We never read other clients' offers; just release them.
        if let wl_data_device::Event::DataOffer { id } = ev {
            id.destroy();
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataSource, ()> for State {
    fn event(st: &mut Self, src: &WlDataSource, ev: wl_data_source::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match ev {
            wl_data_source::Event::Send { mime_type, fd } => {
                let Some(a) = st.active.as_ref().filter(|a| &a.source == src) else { return };
                let payload = a.payload.clone();
                // Write on a helper thread so a slow reader can never stall the queue.
                thread::spawn(move || {
                    let data = if mime_type == "text/uri-list" { &payload.uri_list } else { &payload.plain };
                    let _ = File::from(fd).write_all(data);
                });
            }
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                if st.active.as_ref().map(|a| &a.source == src).unwrap_or(false) {
                    st.finish();
                }
            }
            _ => {}
        }
    }
}

delegate_noop!(State: ignore WlDataOffer);
delegate_noop!(State: WlDataDeviceManager);
delegate_noop!(State: WlCompositor);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: ignore WlBuffer);

#[allow(dead_code)]
fn _assert_queue_type(_: &EventQueue<State>) {}
