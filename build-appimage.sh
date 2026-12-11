#!/bin/sh
# Build a self-contained TuxUninstaller AppImage.
#
# Usage:
#   ./build-appimage.sh            # build with the local Rust toolchain
#   ./build-appimage.sh --docker   # build in rust:1.95-slim-bullseye (glibc 2.31)
#
# The Docker variant is recommended for releases because the resulting binary
# also runs on older distributions such as Debian 11 or Ubuntu 20.04.
set -eu

ROOT="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
APP_ID="org.tuxuninstaller.TuxUninstaller"
ARCH="x86_64"
DIST="$ROOT/dist"
APPDIR="$DIST/TuxUninstaller.AppDir"
TOOLS="$ROOT/.tools"
USEDOCKER=0

for arg in "$@"; do
    case "$arg" in
        --docker) USEDOCKER=1 ;;
        --help|-h)
            sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) echo "Unknown option: $arg" >&2; exit 2 ;;
    esac
done

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
BINARY="$ROOT/target/release/tuxuninstaller"

say() { printf '\033[1;36m==>\033[0m %s\n' "$*"; }

if [ "$USEDOCKER" -eq 1 ]; then
    if ! command -v docker >/dev/null 2>&1; then
        echo "Docker is required for --docker." >&2
        exit 1
    fi
    say "Building in rust:1.95-slim-bullseye (glibc 2.31 baseline)"
    mkdir -p "$TOOLS/cargo" "$ROOT/target-docker"
    docker run --rm \
        -v "$ROOT":/src \
        -v "$TOOLS/cargo":/cargo \
        -e CARGO_HOME=/cargo \
        -e CARGO_TARGET_DIR=/src/target-docker \
        -w /src \
        rust:1.95-slim-bullseye \
        cargo build --release --locked
    BINARY="$ROOT/target-docker/release/tuxuninstaller"
else
    say "Building with the local Rust toolchain"
    (cd "$ROOT" && cargo build --release --locked)
fi

if [ ! -x "$BINARY" ]; then
    echo "Build failed: $BINARY not found." >&2
    exit 1
fi

say "Assembling AppDir"
rm -rf "$APPDIR"
mkdir -p \
    "$APPDIR/usr/bin" \
    "$APPDIR/usr/share/applications" \
    "$APPDIR/usr/share/icons/hicolor/scalable/apps" \
    "$APPDIR/usr/share/icons/hicolor/256x256/apps" \
    "$APPDIR/usr/share/icons/hicolor/512x512/apps"

install -m 755 "$BINARY" "$APPDIR/usr/bin/tuxuninstaller"
install -m 644 "$ROOT/data/$APP_ID.desktop" "$APPDIR/$APP_ID.desktop"
install -m 644 "$ROOT/data/$APP_ID.desktop" "$APPDIR/usr/share/applications/$APP_ID.desktop"

SVG="$ROOT/data/$APP_ID.svg"
install -m 644 "$SVG" "$APPDIR/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"

make_png() {
    size="$1"
    out="$2"
    if command -v rsvg-convert >/dev/null 2>&1; then
        rsvg-convert -w "$size" -h "$size" "$SVG" -o "$out"
    elif command -v magick >/dev/null 2>&1; then
        magick -background none "$SVG" -resize "${size}x${size}" "$out"
    elif command -v convert >/dev/null 2>&1; then
        convert -background none "$SVG" -resize "${size}x${size}" "$out"
    else
        echo "Need rsvg-convert or ImageMagick to render the icon." >&2
        exit 1
    fi
}

make_png 256 "$APPDIR/$APP_ID.png"
make_png 256 "$APPDIR/usr/share/icons/hicolor/256x256/apps/$APP_ID.png"
make_png 512 "$APPDIR/usr/share/icons/hicolor/512x512/apps/$APP_ID.png"
ln -sf "$APP_ID.png" "$APPDIR/.DirIcon"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
# Make the bundled desktop file and icons visible to desktop integration
# helpers without hiding the system data directories.
if [ -n "${XDG_DATA_DIRS:-}" ]; then
    export XDG_DATA_DIRS="$HERE/usr/share:${XDG_DATA_DIRS}"
else
    export XDG_DATA_DIRS="$HERE/usr/share:/usr/local/share:/usr/share"
fi
exec "$HERE/usr/bin/tuxuninstaller" "$@"
EOF
chmod 755 "$APPDIR/AppRun"

TOOL="$TOOLS/appimagetool-$ARCH.AppImage"
if [ ! -x "$TOOL" ]; then
    say "Downloading appimagetool"
    mkdir -p "$TOOLS"
    if ! curl -fL --retry 3 -o "$TOOL" \
        "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARCH.AppImage"; then
        rm -f "$TOOL"
        echo "Could not download appimagetool. Install it in PATH and rerun." >&2
        exit 1
    fi
    chmod 755 "$TOOL"
fi

say "Creating AppImage"
OUT="$DIST/TuxUninstaller-$VERSION-$ARCH.AppImage"
rm -f "$OUT"
# APPIMAGE_EXTRACT_AND_RUN works without FUSE, including inside containers.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$ARCH" \
    "$TOOL" --no-appstream "$APPDIR" "$OUT"

( cd "$DIST" && sha256sum "$(basename "$OUT")" > "$(basename "$OUT").sha256" )

say "Done"
printf '  %s\n  %s\n' "$OUT" "$OUT.sha256"
