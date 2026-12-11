#!/bin/sh
# Remove a user installation created by ./install.sh.
#
# Usage:
#   ./uninstall.sh           # keep settings and history
#   ./uninstall.sh --purge   # also remove settings and history
set -eu

APP_ID="org.tuxuninstaller.TuxUninstaller"
PREFIX="${PREFIX:-$HOME/.local}"
PURGE=0

for arg in "$@"; do
    case "$arg" in
        --purge) PURGE=1 ;;
        --help|-h)
            sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) echo "Unknown option: $arg" >&2; exit 2 ;;
    esac
done

printf 'Remove TuxUninstaller from %s? [y/N] ' "$PREFIX"
read -r answer
case "$answer" in
    y|Y|yes|YES) ;;
    *) echo "Cancelled."; exit 0 ;;
esac

rm -f "$PREFIX/bin/tuxuninstaller"
rm -f "$PREFIX/share/applications/$APP_ID.desktop"
rm -f "$PREFIX/share/icons/hicolor/256x256/apps/$APP_ID.png"
rm -rf "$PREFIX/share/tuxuninstaller"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "$PREFIX/share/applications" 2>/dev/null || true
fi

echo "TuxUninstaller was removed."
if [ "$PURGE" -eq 1 ]; then
    rm -rf "$HOME/.config/tuxuninstaller" "$HOME/.local/state/tuxuninstaller"
    echo "Settings and history were removed as well."
else
    echo "Personal settings and history were kept:"
    echo "  ~/.config/tuxuninstaller"
    echo "  ~/.local/state/tuxuninstaller"
    echo "Run ./uninstall.sh --purge to delete them too."
fi
