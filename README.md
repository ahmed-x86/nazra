# Nazra (نظرة)

Minimal image viewer for Linux, built with Rust and Slint.

## Usage

```sh
cargo run --release -- "/path/to/photo.jpg"
```

Or install it:

```sh
cargo install --path .
nazra "/path/to/photo.jpg"
```

Run it without a path to open an empty window.

## Supported formats

Every format the [`image`](https://crates.io/crates/image) crate supports
(PNG, JPEG, GIF, WebP, BMP, TIFF, TGA, ICO, AVIF, QOI, ...) plus SVG.

The format is detected from the file contents, not the file extension, so
mislabelled files (for example a PNG saved as `.jpg`) still open correctly.
EXIF orientation is applied automatically.
