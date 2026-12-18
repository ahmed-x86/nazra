use std::{
    env,
    path::{Path, PathBuf},
    process,
};

use image::{DynamicImage, ImageDecoder, ImageReader};
use slint::SharedPixelBuffer;

slint::include_modules!();

fn load_image(path: &Path) -> Result<slint::Image, Box<dyn std::error::Error>> {
    let bytes = std::fs::read(path)?;

    // The `image` crate does not handle SVG, so let Slint render those.
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
    let looks_like_svg = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
        || head.trim_start().starts_with("<svg")
        || (head.trim_start().starts_with("<?xml") && head.contains("<svg"));
    if looks_like_svg {
        return Ok(slint::Image::load_from_svg_data(&bytes)?);
    }

    // Guess the format from the file contents instead of the extension, so
    // mislabelled files (for example a PNG saved as .jpg) still open.
    let reader = ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);

    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut buffer = SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
    buffer.make_mut_bytes().copy_from_slice(rgba.as_raw());
    Ok(slint::Image::from_rgba8(buffer))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args_os().nth(1).map(PathBuf::from);
    let window = MainWindow::new()?;

    if let Some(path) = path {
        match load_image(&path) {
            Ok(picture) => {
                let name = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                window.set_picture(picture);
                window.set_has_picture(true);
                window.set_file_name(name.into());
            }
            Err(error) => {
                eprintln!("Failed to open image {}: {error}", path.display());
                process::exit(1);
            }
        }
    }

    window.run()?;
    Ok(())
}
