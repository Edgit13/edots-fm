# Edots Files

**A fast, theme-aware file manager for the Edots desktop.**
Rust + egui, no GTK, no Qt, and no second design system: it reads the same
`theme.json` / `colors.json` files as the Quickshell bar and follows the shell
live.

[![Rust](https://img.shields.io/badge/Rust-2021-000000?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![egui](https://img.shields.io/badge/UI-egui%20%2F%20eframe-6B4EBA?style=flat-square)](https://github.com/emilk/egui)
[![License](https://img.shields.io/badge/License-MIT-000000?style=flat-square)](LICENSE)
[![Edots](https://img.shields.io/badge/Part%20of-Edots-E01B24?style=flat-square)](https://github.com/Edgit13/Dotfiles)

<img src="assets/screenshot.png" alt="Edots Files showing the Wallpapers folder with thumbnails" width="100%">

Edots Files is a native file manager for Wayland and X11 desktops. It keeps the
shell's **Material 3**, **Nothing** and **Linear** languages rather than shipping
a fourth look, and switches between them as soon as `theme.json` changes. On a
machine without Edots it also works standalone, with its own design and accent
picker.

## Features

| | |
|---|---|
| 🎨 **Follows the shell** | Reads `~/.config/quickshell/config/theme.json` and `colors.json` (or `colors-linear.json`) once a second, cross-fades the palette, and keeps the design, mode, UI scale and animation speed in sync. |
| 🗂 **Tabs and places** | Tabs with middle-click close, a places sidebar, back/forward/up history, in-folder search, hidden files and a details/list/grid switch. |
| 🖼 **Thumbnails** | PNG, JPEG, WebP and GIF previews from the `image` crate, loaded off the UI thread. |
| ⌨️ **Keyboard first** | Address bar, search, tabs, copy/cut/paste, trash and permanent delete, rename, new folder, refresh and history — all with familiar shortcuts. |
| 🪟 **Single instance** | `edots-fm <path>` forwards the path over a Unix socket and opens a tab in the running window. Middle-click a folder or place to open it in a new tab. |
| 🎛 **Settings inside** | A gear in the sidebar (`Ctrl+,`) for theme source, design, mode, accent, corner radius, UI scale, animation speed, fonts, view, sorting and the start folder. |
| 🧪 **Standalone mode** | Auto / Edots / Standalone theme sources; standalone mode has its own palette and persists to `~/.config/edots-fm/settings.json`. |

## Build and run

```sh
git clone https://github.com/Edgit13/edots-fm
cd edots-fm

cargo build --release
./target/release/edots-fm            # opens your home folder
./target/release/edots-fm ~/Pictures # opens a folder
```

Requirements: Rust stable (2021 edition), Wayland or X11, and `xdg-open` for
"open with". Optional fonts: Google Sans Flex / IBM Plex Sans and JetBrains Mono.

## Install

```sh
./install.sh
```

The script builds the release binary and installs:

```text
~/.local/bin/edots-fm
~/.local/share/applications/edots-fm.desktop
~/.local/share/icons/hicolor/scalable/apps/edots-fm.svg
```

Make sure `~/.local/bin` is on `PATH`, then launch **Edots Files** from the app
launcher or run `edots-fm`.

## Keyboard

| Key | Action |
|---|---|
| `Ctrl+L` | Address bar |
| `Ctrl+F` | Search the current folder |
| `Ctrl+H` | Hidden files |
| `Ctrl+T` / `Ctrl+W` | New tab / close tab |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste |
| `Del` / `Shift+Del` | Move to trash / delete permanently |
| `F2` / `F5` | Rename / refresh |
| `Ctrl+Shift+N` | New folder |
| `Alt+←` / `Alt+→` / `Alt+↑` | Back / forward / up |
| `Ctrl+,` | Settings |

## Theme sync

Auto mode uses Edots when its config exists, otherwise standalone. The Edots
source reads:

```text
~/.config/quickshell/config/theme.json     design · mode · uiScale · animationSpeed
~/.config/quickshell/config/colors.json    Material palette
~/.config/quickshell/config/colors-linear.json  Linear palette
```

Nothing keeps its fixed black/white/red palette. If the files disappear the app
falls back to its own settings instead of breaking.

## IPC

`$XDG_RUNTIME_DIR/edots-fm.sock` accepts one command per line:

```text
open <path>     open a path in the current window
tab <path>      open a path in a new tab
theme           re-read the shell theme now
focus           raise the existing window
```

`edots-fm <path>` uses the same socket, so it never starts a second window.

## License

MIT © 2026 Nook. See [LICENSE](LICENSE).

Edots Files is part of the [Edots](https://github.com/Edgit13/Dotfiles)
desktop. The shell, installer and plugins live in their own repositories.
