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
