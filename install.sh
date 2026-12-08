#!/usr/bin/env bash
# Build and install Edots Files into the user's local prefix.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

cargo build --release

install -Dm755 target/release/edots-fm "$HOME/.local/bin/edots-fm"
install -Dm644 edots-fm.desktop "$HOME/.local/share/applications/edots-fm.desktop"
install -Dm644 assets/edots-fm.svg "$HOME/.local/share/icons/hicolor/scalable/apps/edots-fm.svg"
echo "Installed. Run: edots-fm"
