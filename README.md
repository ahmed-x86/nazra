# Nazra (نظرة)

**نظرة** means *a glance* in Arabic.

A minimal image viewer for Linux with a classic photo-viewer look, built with
Rust and [Slint](https://slint.dev).

[![Release](https://github.com/ahmed-x86/nazra/actions/workflows/release.yml/badge.svg)](https://github.com/ahmed-x86/nazra/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/ahmed-x86/nazra)](https://github.com/ahmed-x86/nazra/releases/latest)

## Features

- **Format detection from the file contents**, not the extension, so a PNG
  saved as `.jpg` still opens correctly.
- Wide format support through the [`image`](https://crates.io/crates/image)
  crate: PNG, JPEG, GIF, WebP, BMP, TIFF, TGA, ICO, QOI, PNM, OpenEXR and
  Radiance HDR, plus SVG.
- **Previous / next** buttons move through the images in the same folder,
sorted by file name.
- **Zoom in and zoom out** with the toolbar buttons, the mouse wheel or
touchpad scroll, and pinch gestures. The **fit** button scales the picture
to the window.
- Automatic **EXIF orientation**, so phone photos are not sideways.
- Starts without an argument: `nazra` opens an empty window.
- **Desktop integration** (freedesktop.org): appears in the application menu
  and in the right-click **Open With** list of every file manager that follows
  the Desktop Entry and Shared MIME-info specifications (Nautilus, Dolphin,
  Nemo, Thunar, PCManFM, Caja, ...), with its own icon.
- Runs on both **Wayland** and **X11**.
- Size-optimized release builds (`--profile dist`) for small binaries.

## Usage

Open an image directly:

```sh
nazra "/path/to/photo.jpg"
```

Run without a path to open an empty window:

```sh
nazra
```

`file://` URIs work too, and `nazra --help` / `nazra --version` do what you
expect.

## Desktop integration

The packages install the desktop entry, the AppStream metadata, the icon in
every size, and a man page:

| File | Where |
| --- | --- |
| `io.github.ahmed_x86.Nazra.desktop` | `/usr/share/applications/` |
| `io.github.ahmed_x86.Nazra.metainfo.xml` | `/usr/share/metainfo/` |
| `io.github.ahmed_x86.Nazra.svg` + PNG 16-512 px | `/usr/share/icons/hicolor/` |
| `nazra.1` | `/usr/share/man/man1/` |

The desktop entry lists every image type Nazra can open in `MimeType=`, which
is what puts **Nazra** in the right-click **Open With** menu. It does not take
over your default viewer. To make it the default for a type:

```sh
xdg-mime default io.github.ahmed_x86.Nazra.desktop image/png image/jpeg
```

The window's Wayland `app_id` / X11 `WM_CLASS` is `io.github.ahmed_x86.Nazra`,
the same as the desktop file name, so docks and taskbars show the right icon.

## Install

### Prebuilt packages

Grab the latest package for your distribution from the
[Releases](https://github.com/ahmed-x86/nazra/releases) page:

- portable `.tar.gz` (also installs the menu entry and icon, see below)
- Debian / Ubuntu `.deb`
- Fedora / RPM `.rpm`
- Arch Linux `.pkg.tar.zst`
- Void Linux `.xbps` (glibc and musl)

### Portable tarball

```sh
tar xf nazra-*-linux-x86_64.tar.gz && cd nazra-*-linux-x86_64
sudo make install PREFIX=/usr BIN=./nazra     # or: make install PREFIX=$HOME/.local BIN=./nazra
```

`sudo make uninstall PREFIX=/usr` removes it again.

### From source

```sh
git clone https://github.com/ahmed-x86/nazra.git
cd nazra
make
sudo make install PREFIX=/usr
```

`cargo install --path .` installs only the binary, without the menu entry and
icon. Or run it without installing:

```sh
cargo run --release -- "/path/to/photo.jpg"
```

## Build

Linux build dependencies (Debian/Ubuntu):

```sh
sudo apt install pkg-config libfontconfig-dev libfreetype-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev \
  libxcb1-dev libgl1-mesa-dev
```

Normal release build:

```sh
cargo build --release
```

Smallest possible binary (slower to build):

```sh
cargo build --profile dist
```

The `dist` profile uses `opt-level = "z"`, fat LTO, a single codegen unit,
`panic = "abort"` and stripped symbols.

## Project layout

```
src/main.rs   Image loading and window setup
ui/app.slint  The Slint user interface
build.rs      Compiles the Slint UI at build time
data/         Desktop entry, AppStream metadata, icons and man page
packaging/    RPM spec and PKGBUILD (the other formats are built by the workflow)
Makefile      Installs everything in the freedesktop.org layout
```

`make install` is the single source of truth for the file layout: every
package in the release workflow is produced from it. `make check` validates
the desktop entry and the AppStream file (needs `desktop-file-utils` and
`appstream`).

## License

MIT, see [LICENSE](LICENSE). The icon is original artwork made for this project
and is released under the same license.
