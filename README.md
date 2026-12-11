# Edots Files

Rust + egui (glow) file manager. Follows the Edots shell theme live.

    cargo build --release
    install -Dm755 target/release/edots-fm ~/.local/bin/edots-fm

Settings: gear in the sidebar or Ctrl+, — stored in ~/.config/edots-fm/settings.json.
Theme source: Auto (follow Edots if its config exists, else standalone) / Edots / Standalone.
Standalone: pick design, mode, accent color, corner radius, UI scale, animation speed, fonts, view/sort/start folder.

Theme sync with Edots (polled once/second by mtime, cross-faded):
- design / mode / uiScale / animationSpeed: any JSON in ~/.config/quickshell/config (or ~/.config/quickshell)
- colors.json (Material), colors-linear.json (Linear); Nothing uses its fixed palette

Keys: Ctrl+L address, Ctrl+F search, Ctrl+H hidden, Ctrl+T/W tabs, Ctrl+C/X/V, Del trash,
Shift+Del delete, F2 rename, F5 refresh, Ctrl+Shift+N new folder, Alt+←/→/↑, arrows, Enter.
Drag out: drag files past the window edge to hand them to other apps (browser upload areas, chats,
other file managers) as real file drops (text/uri-list). Wayland only; on X11 it is disabled.
Middle-click: folder/place -> new tab, tab -> close.
Drag and drop: drag the selection onto a folder card/row or a sidebar place to move it;
hold Ctrl to copy. Files dropped from another app are copied into the folder under the
pointer, or into the current folder when the background is targeted.

IPC: $XDG_RUNTIME_DIR/edots-fm.sock — lines: `open <path>`, `tab <path>`, `theme`, `focus`.
`edots-fm <path>` while running opens a tab in the existing window.
Needs: xdg-open. Optional fonts: Google Sans Flex / IBM Plex Sans, JetBrains Mono.

Search (Nautilus-style): just start typing or press Ctrl+F — recursive, live, runs in a background thread.
Filters (funnel button): scope (This folder / Home / Computer), file contents, type, modified.
A type/date filter alone lists everything of that kind. Esc leaves search. Right-click a result ->
"Open containing folder". Several words = all must appear in the name.

Pinned (bookmarks, ~/.config/edots-fm/bookmarks.json): folders AND files.
Pin: Ctrl+D, the star in the address bar, or right-click -> "Pin to sidebar". Ctrl+1..9 jump to a pin.
On a pin: click = open, middle-click = new tab, drag = reorder, right-click = Edit (name, icon, color),
move up/down, remove, copy path. Missing paths are dimmed. IPC: `pin <path>` toggles a pin.
Settings -> Sidebar: hide default places / devices to keep only your pins.

## Advanced search

`Ctrl+Shift+F` (or the funnel button → *Advanced*) opens the full panel:
scope (folder / Home / Computer / custom path), subfolders, skip `.git`/`node_modules`/`target`,
match mode (words / exact phrase / wildcard `* ?` / regex) + match case, file **contents** with the
first matching line shown in results, several file types at once, extensions, Modified / Created /
Accessed with presets or a `YYYY-MM-DD` range, size presets or min/max (`500kb`, `2gb`).

Operators in the search box: `ext:png,jpg` `type:image` `size:>5mb` `size:1mb..10mb` `modified:7d`
`path:docs` `-skipword` `"exact phrase"`.

Saved searches live in `~/.config/edots-fm/searches.json` (click to apply, right-click to delete).

## Compress…

Right-click → **Compress…** (works on a multi-selection). Choose the name, format
(`.zip`, `.tar.gz`, `.tar.xz`, `.tar.zst`, `.tar.bz2`, `.7z`, `.tar`), compression level, an optional
password and, for `.7z`, split volumes (`-v<N>m`). Runs in the background with the usual progress bar and
selects the new archive when done.

* zip (AES-256 password), tar, tar.gz are written natively — no external tools needed.
* tar.xz / tar.zst / tar.bz2 need `tar` + `xz` / `zstd` / `bzip2`; `.7z` needs `7zz`, `7z` or `7za`
  (Arch: `pacman -S 7zip` or `p7zip`). Formats whose tool is missing say what to install.
* "ZipCrypto (compatible)" uses the `zip` tool: weak, but opens in Windows Explorer; its password is
  visible in `ps` to other local users while the archive is created (AES-256 / 7z are fed via stdin or in-process).
* `cargo test compress -- --ignored` creates every format and verifies it with unzip / 7z / tar.
