//! The facts shown by the "?" button: file, size, format and camera data.

use std::{
    fs::{self, File},
    io::BufReader,
    path::Path,
    time::SystemTime,
};

use image::{ColorType, ImageDecoder, ImageFormat, ImageReader};

use crate::decode;

pub struct Row {
    pub label: &'static str,
    pub value: String,
}

fn row(label: &'static str, value: impl Into<String>) -> Row {
    Row {
        label,
        value: value.into(),
    }
}

fn format_name(format: ImageFormat) -> String {
    let name = match format {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Gif => "GIF",
        ImageFormat::WebP => "WebP",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Ico => "ICO",
        ImageFormat::Tga => "TGA",
        ImageFormat::Qoi => "QOI",
        ImageFormat::Avif => "AVIF",
        ImageFormat::OpenExr => "OpenEXR",
        ImageFormat::Hdr => "Radiance HDR",
        ImageFormat::Pnm => "PNM",
        other => return format!("{other:?} ({})", other.to_mime_type()),
    };
    format!("{name} ({})", format.to_mime_type())
}

fn color_name(color: ColorType) -> String {
    let channels = u32::from(color.channel_count());
    let kind = match channels {
        1 => "Grayscale",
        2 => "Grayscale + alpha",
        3 => "RGB",
        _ => "RGBA",
    };
    if matches!(color, ColorType::Rgb32F | ColorType::Rgba32F) {
        format!("{kind}, 32-bit float")
    } else {
        format!("{kind}, {} bits per channel", u32::from(color.bits_per_pixel()) / channels)
    }
}

/// "1.04 MiB (1,085,305 bytes)"
fn file_size(bytes: u64) -> String {
    let digits = bytes.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let value = bytes as f64;
    if bytes < 1024 {
        format!("{grouped} bytes")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB ({grouped} bytes)", value / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MiB ({grouped} bytes)", value / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GiB ({grouped} bytes)", value / (1024.0 * 1024.0 * 1024.0))
    }
}

fn local_time(time: SystemTime) -> Option<String> {
    let stamp = jiff::Timestamp::try_from(time).ok()?;
    let local = stamp.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(local.strftime("%Y-%m-%d %H:%M").to_string())
}

/// Collect everything worth showing about `path`. `size` is the pixel size
/// of the picture as it is shown (already turned upright).
pub fn gather(path: &Path, size: (u32, u32)) -> Vec<Row> {
    let mut rows = Vec::new();
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    rows.push(row("Name", name));

    let mut color = None;
    if decode::is_svg(path) {
        rows.push(row("Type", "SVG (image/svg+xml), vector image"));
    } else if let Ok(file) = File::open(path) {
        if let Ok(reader) = ImageReader::new(BufReader::new(file)).with_guessed_format() {
            if let Some(format) = reader.format() {
                rows.push(row("Type", format_name(format)));
            }
            color = reader
                .into_decoder()
                .ok()
                .map(|decoder| color_name(decoder.color_type()));
        }
    }

    let (width, height) = size;
    if width > 0 && height > 0 {
        let megapixels = f64::from(width) * f64::from(height) / 1_000_000.0;
        let mut text = format!("{width} × {height} pixels");
        if megapixels >= 0.1 {
            text.push_str(&format!(" ({megapixels:.1} MP)"));
        }
        rows.push(row("Dimensions", text));
    }
    if let Some(color) = color {
        rows.push(row("Colors", color));
    }

    if let Ok(meta) = fs::metadata(path) {
        rows.push(row("File size", file_size(meta.len())));
        if let Some(modified) = meta.modified().ok().and_then(local_time) {
            rows.push(row("Modified", modified));
        }
    }

    exif_rows(path, &mut rows);

    if let Some(folder) = path.parent() {
        rows.push(row("Folder", folder.display().to_string()));
    }
    rows
}

/// Camera data stored in the file, when there is any.
fn exif_rows(path: &Path, rows: &mut Vec<Row>) {
    let Ok(file) = File::open(path) else { return };
    let Ok(exif) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) else {
        return;
    };
    let text = |tag: exif::Tag| -> Option<String> {
        let field = exif.get_field(tag, exif::In::PRIMARY)?;
        let value = field.display_value().with_unit(&exif).to_string();
        let value = value.trim_matches('"').trim().to_string();
        (!value.is_empty()).then_some(value)
    };

    let make = text(exif::Tag::Make);
    let model = text(exif::Tag::Model);
    let camera = match (make, model) {
        (Some(make), Some(model)) if model.starts_with(&make) => Some(model),
        (Some(make), Some(model)) => Some(format!("{make} {model}")),
        (make, model) => make.or(model),
    };
    if let Some(camera) = camera {
        rows.push(row("Camera", camera));
    }
    for (label, tag) in [
        ("Lens", exif::Tag::LensModel),
        ("Taken", exif::Tag::DateTimeOriginal),
        ("Exposure", exif::Tag::ExposureTime),
        ("Aperture", exif::Tag::FNumber),
        ("ISO", exif::Tag::PhotographicSensitivity),
        ("Focal length", exif::Tag::FocalLength),
    ] {
        if let Some(value) = text(tag) {
            rows.push(row(label, value));
        }
    }
}
