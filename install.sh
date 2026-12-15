#!/bin/sh
# Install a built TuxUninstaller AppImage for the current user.
#
# Usage:
#   ./install.sh [path/to/TuxUninstaller.AppImage]
#
# When no path is given, the newest dist/TuxUninstaller-*.AppImage is used.
set -eu

APP_ID="org.tuxuninstaller.TuxUninstaller"
PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"
APP_DIR="$PREFIX/share/tuxuninstaller"
APPLICATIONS_DIR="$PREFIX/share/applications"
ICON_DIR="$PREFIX/share/icons/hicolor/256x256/apps"
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"

say() { printf '%s\n' "$*"; }

SOURCE="${1:-}"
if [ -z "$SOURCE" ]; then
    SOURCE="$(ls -1t "$ROOT"/dist/TuxUninstaller-*.AppImage 2>/dev/null | head -1 || true)"
fi
if [ -z "$SOURCE" ] || [ ! -f "$SOURCE" ]; then
    say "No AppImage found. Build one with ./build-appimage.sh or pass its path:"
    say "  ./install.sh dist/TuxUninstaller-2.0.0-beta.3-x86_64.AppImage"
    exit 1
fi

SOURCE="$(CDPATH= cd -- "$(dirname -- "$SOURCE")" && pwd)/$(basename -- "$SOURCE")"
TARGET="$APP_DIR/TuxUninstaller.AppImage"

say "Installing TuxUninstaller from $SOURCE"
mkdir -p "$BIN_DIR" "$APP_DIR" "$APPLICATIONS_DIR" "$ICON_DIR"

install -m 755 "$SOURCE" "$TARGET"

cat > "$BIN_DIR/tuxuninstaller" <<EOF
#!/bin/sh
exec "$TARGET" "\$@"
EOF
chmod 755 "$BIN_DIR/tuxuninstaller"

sed "s|^Exec=.*|Exec=\"$BIN_DIR/tuxuninstaller\"|" \
    "$ROOT/data/$APP_ID.desktop" > "$APPLICATIONS_DIR/$APP_ID.desktop"

if [ -f "$ROOT/data/$APP_ID.png" ]; then
    install -m 644 "$ROOT/data/$APP_ID.png" "$ICON_DIR/$APP_ID.png"
fi

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "$APPLICATIONS_DIR" 2>/dev/null || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true
fi

say ""
say "Installed. Start it from your application menu or with: tuxuninstaller"
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) say "Note: $BIN_DIR is not in your PATH. Run $BIN_DIR/tuxuninstaller instead." ;;
esac
say "Remove it later with: ./uninstall.sh"
