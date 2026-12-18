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
  crate: PNG, JPEG, GIF, WebP, BMP, TIFF, TGA, ICO, AVIF, QOI and more, plus SVG.
- Automatic **EXIF orientation**, so phone photos are not sideways.
- Starts without an argument: `nazra` opens an empty window.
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

## Install

### Prebuilt packages

Grab the latest package for your distribution from the
[Releases](https://github.com/ahmed-x86/nazra/releases) page:

- portable `.tar.gz`
- Debian / Ubuntu `.deb`
- Fedora / RPM `.rpm`
- Arch Linux `.pkg.tar.zst`
- Void Linux `.xbps` (glibc and musl)

### From source

```sh
git clone https://github.com/ahmed-x86/nazra.git
cd nazra
cargo install --path .
```

Or run it without installing:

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
```
