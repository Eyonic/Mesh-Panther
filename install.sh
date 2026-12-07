#!/bin/sh
# Build gcode-cad and install it for the current user:
#   ~/.local/bin/gcode-cad, a menu entry, and "Open with" for .gcode files.
set -eu
cd "$(dirname "$0")"
cargo build --release -p gc-app
install -Dm755 target/release/gcode-cad "$HOME/.local/bin/gcode-cad"
install -Dm644 dist/gcode-cad.desktop "$HOME/.local/share/applications/gcode-cad.desktop"
install -Dm644 dist/gcode-cad.svg "$HOME/.local/share/icons/hicolor/scalable/apps/gcode-cad.svg"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$HOME/.local/share/applications" || true
echo "Installed. Run: gcode-cad [file.gcode]"
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "Note: $HOME/.local/bin is not in your PATH." ;; esac
