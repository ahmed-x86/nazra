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
  sorted by file name. The keyboard works too: `←` / `→`, `A` / `D`, or the
  vim motions `H` / `L` (and `K` / `J`).
- **Fast opening and browsing.** Large pictures appear from a small cached
  preview while the full image is still being decoded, and the previous and
  next pictures are preloaded in RAM. See [Cache](#cache).
- **Zoom** like the Windows 7 photo viewer: the magnifier button opens a
  vertical zoom slider. The mouse wheel and Ctrl + scroll zoom at the pointer,
  a double-click switches between fit and actual size, and the **fit** button
  scales the picture to the window.
- **Move** a zoomed picture by dragging it, or with a two-finger scroll on a
  touchpad. See [Mouse and touchpad](#mouse-and-touchpad).
- The **?** button shows information about the current picture: name, type,
  dimensions, file size, colors, modification date, camera data (EXIF) and
  folder.
- **Menu bar**: **File** (Open With, Exit), **Print**, **E-mail** and
  **Open**, wired to freedesktop.org tools:
  - Print checks CUPS with `lpstat -p` and prints with `lp`.
  - Open With lists the installed programs whose `.desktop` file lists the
    picture's MIME type in `MimeType=` and opens the picture with the one you
    pick. It never changes the default program.
  - Open opens a file chooser (Zenity, Yad or KDialog) to pick an image.
  - E-mail opens the mail program with `xdg-email --attach`.
- The **rotate** buttons turn the picture 90° left or right.
- The **▶** button shows the picture full screen, with no toolbars. Esc leaves
  full screen.
- The red **×** button asks first with a centred notice (red **Yes** or
  **Cancel**), then moves the picture to the trash and shows the next one.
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

## Keyboard

| Keys | Action |
| --- | --- |
| `←`, `A`, `H`, `K` | Previous image |
| `→`, `D`, `L`, `J` | Next image |
| `+`, `=` / `-` | Zoom in / out |
| `0` | Fit to window |
| `Esc` | Close a menu, dialog, the information panel or the zoom slider |

## Mouse and touchpad

| Input | Action |
| --- | --- |
| Mouse wheel | Zoom at the pointer |
| Ctrl + scroll | Zoom at the pointer (wheel or touchpad) |
| Two-finger scroll (touchpad) | Move a zoomed picture |
| Drag with the mouse | Move a zoomed picture |
| Double-click / double-tap | Switch between fit and actual size |

A mouse wheel is told apart from a touchpad by its scroll steps: a wheel
reports whole notches, a touchpad reports small continuous amounts.

Pinch-to-zoom is only delivered to applications by the windowing library on
macOS and iOS. On Linux (Wayland and X11) it never reaches Nazra, so use
Ctrl + two-finger scroll or a double-tap there. The pinch handler stays in
place for platforms that do report it.

## Cache

Nazra writes a downscaled preview (at most 1920 px on the long side) of every
large picture to `$XDG_CACHE_HOME/nazra/previews` (`~/.cache/nazra/previews`)
the first time it opens it. Opening the same picture again shows that preview
straight away, then swaps in the full image. A preview is tied to the file's
path, size and modification time, so an edited picture never shows an old
preview. The cache is trimmed to 256 MiB, and it is always safe to delete.

The first time a large picture is opened there is no preview yet, so it still
has to be decoded once; the window itself no longer waits for that.

The previous and next pictures are also decoded in the background and kept in
RAM, up to a budget of 384 MiB for full-size pictures. Beyond that only their
previews stay in RAM.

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
src/main.rs       Window setup, navigation, trash
src/loader.rs     Background loading and the RAM cache
src/decode.rs     Decoding and preview generation
src/diskcache.rs  Preview cache on disk
src/folder.rs     Cached folder listing
ui/app.slint      The Slint user interface
build.rs      Compiles the Slint UI at build time
data/         Desktop entry, AppStream metadata, icons and man page
packaging/    RPM spec and PKGBUILD (the other formats are built by the workflow)
Makefile      Installs everything in the freedesktop.org layout
```

See [CHANGELOG.md](CHANGELOG.md) for the release history.

`make install` is the single source of truth for the file layout: every
package in the release workflow is produced from it. `make check` validates
the desktop entry and the AppStream file (needs `desktop-file-utils` and
`appstream`).

## License

MIT, see [LICENSE](LICENSE). The icon is original artwork made for this project
and is released under the same license.
