//! Image decoding, preview generation and the pixel buffers that are shared
//! between the loader threads and the UI.

use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
};

use image::{
    codecs::{
        jpeg::JpegEncoder,
        png::{CompressionType, FilterType as PngFilter, PngEncoder},
    },
    imageops::FilterType,
    metadata::Orientation,
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader,
};
use slint::{Rgba8Pixel, SharedPixelBuffer};

/// Pixels that can move between threads. The `slint::Image` itself cannot, so
/// it is only built on the UI thread.
pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Longest side of a cached preview. Pictures that are not larger than this
/// are cheap to decode anyway and get no preview.
pub const PREVIEW_MAX: u32 = 1920;
const PREVIEW_QUALITY: u8 = 90;

/// The `image` crate does not handle SVG, so those files are rendered by Slint.
pub fn is_svg(path: &Path) -> bool {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        return true;
    }
    let mut head = [0u8; 1024];
    let read = File::open(path)
        .and_then(|mut file| file.read(&mut head))
        .unwrap_or(0);
    let head = String::from_utf8_lossy(&head[..read]);
    let head = head.trim_start();
    head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg"))
}

fn swaps_sides(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// Decode a picture with its EXIF orientation applied. `on_size` is called
/// with the final pixel size as soon as the header has been read, before the
/// pixels are decoded, so a cached preview can be shown in the meantime.
///
/// The format is guessed from the file contents instead of the extension, so
/// mislabelled files (for example a PNG saved as .jpg) still open. Camera RAW
/// files are the one exception: their extension is checked first, since a
/// RAW file's own container (usually TIFF-based) would otherwise be guessed
/// as a plain, unsupported TIFF variant. See `raw::decode` for why they are
/// handled separately, through their embedded preview JPEG.
pub fn decode(
    path: &Path,
    on_size: impl FnOnce(u32, u32),
) -> Result<DynamicImage, BoxError> {
    if crate::raw::is_raw(path) {
        let image = crate::raw::decode(path)?;
        // RAW preview JPEGs are already correctly oriented by the camera;
        // there is no separate orientation step to apply here.
        on_size(image.width(), image.height());
        return Ok(image);
    }
    let reader = ImageReader::new(BufReader::new(File::open(path)?)).with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let (width, height) = decoder.dimensions();
    if swaps_sides(orientation) {
        on_size(height, width);
    } else {
        on_size(width, height);
    }
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// The real, oriented pixel size of `path`, reading only its header. Used to
/// label a cached preview correctly without paying for a full decode.
pub fn header_dimensions(path: &Path) -> Result<(u32, u32), BoxError> {
    if crate::raw::is_raw(path) {
        // RAW files have no cheap header-only path here (the preview is
        // found by scanning the file), so this falls back to a full decode;
        // it is only ever used for a RAW file that is already a neighbour
        // with a disk-cached preview, which is the uncommon case.
        let image = crate::raw::decode(path)?;
        return Ok((image.width(), image.height()));
    }
    let reader = ImageReader::new(BufReader::new(File::open(path)?)).with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let (width, height) = decoder.dimensions();
    Ok(if swaps_sides(orientation) { (height, width) } else { (width, height) })
}

/// Decode a plain file (a cached preview) without any orientation handling.
pub fn read_plain(path: &Path) -> Result<Pixels, BoxError> {
    let image = ImageReader::open(path)?.with_guessed_format()?.decode()?;
    Ok(to_pixels(&image))
}

/// Convert to the buffer type Slint draws. Opaque RGB pictures, the common
/// case for photos, are converted in a single pass.
pub fn to_pixels(image: &DynamicImage) -> Pixels {
    let mut buffer = Pixels::new(image.width(), image.height());
    match image {
        DynamicImage::ImageRgba8(rgba) => buffer.make_mut_bytes().copy_from_slice(rgba.as_raw()),
        DynamicImage::ImageRgb8(rgb) => {
            for (dst, src) in buffer.make_mut_slice().iter_mut().zip(rgb.pixels()) {
                *dst = Rgba8Pixel::new(src.0[0], src.0[1], src.0[2], 255);
            }
        }
        other => buffer
            .make_mut_bytes()
            .copy_from_slice(other.to_rgba8().as_raw()),
    }
    buffer
}

/// Rotate the pixels by 90 degrees, clockwise or counterclockwise.
pub fn rotate90(pixels: &Pixels, clockwise: bool) -> Pixels {
    let (w, h) = (pixels.width(), pixels.height());
    let src = pixels.as_slice();
    let mut out = Pixels::new(h, w);
    let dst = out.make_mut_slice();
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = if clockwise { (h - 1 - y, x) } else { (y, w - 1 - x) };
            dst[(ny * h + nx) as usize] = src[(y * w + x) as usize];
        }
    }
    out
}

/// A smaller copy for the preview cache, or `None` if the picture is small.
pub fn make_preview(image: &DynamicImage) -> Option<DynamicImage> {
    (image.width().max(image.height()) > PREVIEW_MAX)
        .then(|| image.resize(PREVIEW_MAX, PREVIEW_MAX, FilterType::Triangle))
}

/// Encode a preview: JPEG when it is opaque (small and fast to decode), PNG
/// when it really uses transparency. Returns the bytes and the file extension.
pub fn encode_preview(preview: &DynamicImage) -> Result<(Vec<u8>, &'static str), BoxError> {
    let (width, height) = (preview.width(), preview.height());
    let mut out = Vec::new();
    let translucent = preview.color().has_alpha()
        && preview.to_rgba8().pixels().any(|pixel| pixel.0[3] != 255);
    if translucent {
        let rgba = preview.to_rgba8();
        PngEncoder::new_with_quality(&mut out, CompressionType::Fast, PngFilter::Adaptive)
            .write_image(rgba.as_raw(), width, height, ExtendedColorType::Rgba8)?;
        Ok((out, "png"))
    } else {
        let rgb = preview.to_rgb8();
        JpegEncoder::new_with_quality(&mut out, PREVIEW_QUALITY).write_image(
            rgb.as_raw(),
            width,
            height,
            ExtendedColorType::Rgb8,
        )?;
        Ok((out, "jpg"))
    }
}
