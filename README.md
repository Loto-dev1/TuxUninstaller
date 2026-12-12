<p align="center">
  <a href="https://github.com/Loto-dev1/TuxUninstaller/releases/download/v2.0.0-beta.1/TuxUninstaller-2.0.0-x86_64.AppImage">
    <img src="https://img.shields.io/badge/Download_AppImage-v2.0.0--beta.1-2ea44f?style=for-the-badge&logo=linux&logoColor=white" alt="Download TuxUninstaller AppImage">
  </a>
  <a href="https://github.com/Loto-dev1/TuxUninstaller/releases/download/v2.0.0-beta.1/TuxUninstaller-2.0.0-x86_64.AppImage.sha256">
    <img src="https://img.shields.io/badge/SHA256-Checksum-555555?style=for-the-badge" alt="Download SHA256 Checksum">
  </a>
</p>

# TuxUninstaller
> **Beta Notice & Disclaimer:** TuxUninstaller is currently in **public beta**. While user files are moved to the trash by default and system-critical packages are locked, modifying system packages, autostart entries, or leftover folders always carries a risk of unintended changes. **Use this software at your own risk** – the authors assume no liability for data loss or system issues. Please back up important data before testing.
A deliberately careful uninstaller for Linux. TuxUninstaller shows what is
installed, what starts when you log in, and what can be cleaned up safely.
System-critical packages and dependencies are never offered for removal.

The application is written in Rust with egui/eframe, ships as a single native
binary and runs on both X11 and Wayland. The release artifact is a one-click
AppImage that needs no installation.

![TuxUninstaller](docs/screenshot.png)

## The eight sections

| Section | What it shows | What it may change |
| --- | --- | --- |
| **Applications** | Desktop applications from system packages, Flatpak, Snap and AppImages | Remove the program, its launcher and app-owned user data, after confirmation |
| **Startup** | XDG autostart entries and custom systemd user services, filtered by all / active / disabled | Enable/disable, move your own entries to the trash |
| **Extensions** | GNOME Shell extensions and VS Code / VSCodium / Cursor extensions | Enable/disable, remove personal extensions |
| **Leftovers** | Folders under `~/.config`, `~/.local/share`, `~/.var/app` and `~/snap` that cannot be matched to an installed program | Move selected folders to the trash (heuristic, with a warning) |
| **Cleanup** | User caches, trash contents, package-manager caches | Clear caches, clean package caches through the package manager |
| **Updates** | Available updates from the system package manager, Flatpak and Snap | Run the official update commands |
| **History** | Local log of every action | View or clear the history |
| **Settings** | Safety options, feedback and system information | Trash, confirmations, protected entries, dependencies, delete sound |

![Startup entries with the all/active/disabled filter](docs/screenshot-startup.png)

## Safety principles

- **No deep system changes.** TuxUninstaller never removes kernels, libraries,
  boot loaders, drivers or desktop environments. Such packages are detected as
  system components and are read-only in the UI.
- **Dependencies are protected.** On pacman, APT, DNF, Zypper, apk, XBPS and
  Portage systems, TuxUninstaller checks whether a package was installed
  explicitly. If the installation reason cannot be determined reliably, the
  package is locked as a precaution. Pure dependencies are locked by default;
  advanced users can unlock them in Settings while the package manager still
  decides whether removal is safe.
- **Immutable systems stay untouched.** On rpm-ostree systems (for example
  Fedora Silverblue) system packages are not offered for removal. Flatpak,
  Snap and AppImages keep working.
- **Only user data is touched.** Leftovers and extensions live exclusively
  below your home directory, including the Flatpak and Snap data folders
  `~/.var/app` and `~/snap`. Personal files go to the trash by default.
- **Uninstall means the app, not the system.** The package manager removes
  program files and unneeded dependencies from system locations. TuxUninstaller
  additionally removes only the matching launcher, local program file, icons
  and personal folders of that application. Shared folders such as
  `~/.config/autostart`, `~/.config/gtk-3.0`, `~/snap`, `~/.var/app`, Steam or
  Wine data are never treated as app data. The confirmation dialog lists every
  personal path before it is touched.
- **Nothing happens without confirmation.** Destructive actions show a summary
  and the exact command before they run. Every action is written to a local
  history.
- **No telemetry, no network service.** TuxUninstaller talks only to the
  package managers and tools that are already installed on your system. The
  optional delete sound is synthesized locally, so no audio assets are
  downloaded and no license restrictions apply.

Administrator rights are requested through `pkexec` (Polkit) only when a
package manager, system Flatpak or Snap action actually needs them. If
`pkexec` is unavailable, a `sudo` password dialog is offered instead.

## Install the AppImage

Download `TuxUninstaller-2.0.0-x86_64.AppImage`, make it executable and run it:

```sh
chmod +x TuxUninstaller-2.0.0-x86_64.AppImage
./TuxUninstaller-2.0.0-x86_64.AppImage
```

That is the whole installation. The AppImage contains the compiled binary and
its icon; it does not need Python, GTK, libadwaita or any other runtime.

To add TuxUninstaller to your application menu, run the included helper:

```sh
./install.sh path/to/TuxUninstaller-2.0.0-x86_64.AppImage
```

This copies the AppImage to `~/.local/share/tuxuninstaller`, creates a
launcher in `~/.local/bin/tuxuninstaller` and registers a desktop entry and
icon. Remove it again with `./uninstall.sh` (add `--purge` to delete settings
and history too).

### If the AppImage does not start

Some distributions no longer ship FUSE 2 by default. You can either install
`libfuse2` / `fuse` with your package manager, or run the AppImage in
extraction mode:

```sh
./TuxUninstaller-2.0.0-x86_64.AppImage --appimage-extract-and-run
```

On Wayland and X11 the app picks the available backend automatically. If a
compositor misbehaves you can force one:

```sh
WINIT_UNIX_BACKEND=x11 ./TuxUninstaller-2.0.0-x86_64.AppImage
WINIT_UNIX_BACKEND=wayland ./TuxUninstaller-2.0.0-x86_64.AppImage
```

## Build from source

Requirements:

- Rust 1.95 or newer (the crate uses eframe/egui 0.38)
- A C linker (`gcc` or `clang`)
- `rsvg-convert` or ImageMagick for the icon
- Optional: Docker for a portable release build

```sh
cargo build --release
./target/release/tuxuninstaller
```

Or use the helper:

```sh
./run.sh
```

### Create the AppImage

```sh
./build-appimage.sh            # local toolchain
./build-appimage.sh --docker   # reproducible, glibc 2.31 baseline
```

The Docker variant compiles inside `rust:1.95-slim-bullseye`, producing a
binary that also runs on older distributions such as Debian 11 and Ubuntu
20.04. The script assembles the AppDir, downloads `appimagetool` on first use
(without requiring FUSE), and writes the result plus a SHA-256 checksum to
`dist/`.

## Data locations

| Path | Content |
| --- | --- |
| `~/.config/tuxuninstaller/settings.json` | Safety options |
| `~/.local/state/tuxuninstaller/history.jsonl` | Local action history |

Uninstalling the program keeps both directories by default, so your settings
and history survive an upgrade or reinstall.

## Project layout

```
src/
  main.rs        eframe entry point and window icon
  app.rs         state, navigation, dialogs, actions and history logging
  ui/            the eight pages and shared widgets
  packages.rs    application discovery and package-manager removal
  startup.rs     XDG autostart and systemd user services
  extensions.rs  GNOME Shell and editor extensions
  leftovers.rs   orphaned user data folders
  cleanup.rs     caches and trash measurement
  updates.rs     system, Flatpak and Snap updates
  detect.rs      distribution and tool detection
  settings.rs    persisted settings and history format
  util.rs        command execution, privilege handling, trash, path safety
data/            desktop entry and icon for desktop integration
build-appimage.sh, install.sh, uninstall.sh, run.sh
tuxuninstaller/  original Python/GTK implementation, kept for reference
```

## License

MIT. See [LICENSE](LICENSE).

## Development Note

TuxUninstaller is a personal open-source hobby project built with AI coding assistance and tested on real Linux systems (such as CachyOS and Linux Mint). Because it is currently in public beta, bugs or edge cases may still occur — feel free to open an issue if you spot anything!
