use std::{
    env,
    ffi::OsString,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    process,
};

use image::{DynamicImage, ImageDecoder, ImageReader};
use slint::SharedPixelBuffer;

slint::include_modules!();

/// Must match the desktop entry file name (`<APP_ID>.desktop`). Wayland
/// compositors and X11 window managers use it to pair the window with its
/// launcher, which is how the taskbar and dock find the icon.
const APP_ID: &str = "io.github.ahmed_x86.Nazra";

const USAGE: &str = "\
Usage: nazra [FILE | file://URI]

Options:
  -h, --help       Print this help and exit
  -V, --version    Print the version and exit";

/// Turn the argument given by a file manager into a path. Launchers that
/// follow the Desktop Entry spec pass either a plain path (`%f`) or a
/// `file://` URI (`%u`), and URIs are percent-encoded.
fn path_from_arg(arg: OsString) -> PathBuf {
    let Some(text) = arg.to_str() else {
        return PathBuf::from(arg);
    };
    let Some(rest) = text
        .get(..7)
        .filter(|scheme| scheme.eq_ignore_ascii_case("file://"))
        .map(|_| &text[7..])
    else {
        return PathBuf::from(arg);
    };
    // `file://localhost/path` and `file:///path` both mean a local file.
    let rest = match rest.get(..9) {
        Some(host) if host.eq_ignore_ascii_case("localhost") => &rest[9..],
        _ => rest,
    };
    PathBuf::from(OsString::from_vec(percent_decode(rest)))
}

fn percent_decode(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let decoded = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
            if let Some(byte) = decoded {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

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
    let mut path = None;
    let mut only_files = false;
    for arg in env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") if !only_files => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("-V" | "--version") if !only_files => {
                println!("nazra {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--") if !only_files => only_files = true,
            Some(flag) if flag.starts_with('-') && flag.len() > 1 && !only_files => {
                eprintln!("nazra: unknown option '{flag}'\n{USAGE}");
                process::exit(2);
            }
            _ if path.is_none() => path = Some(path_from_arg(arg)),
            // A launcher that passes several files starts one window per
            // file (`%f`), so only the first one is opened here.
            _ => eprintln!("nazra: ignoring extra file {}", arg.to_string_lossy()),
        }
    }

    let window = MainWindow::new()?;
    // Needs the platform that `MainWindow::new()` just initialised, and has
    // to run before the window is shown.
    slint::set_xdg_app_id(APP_ID)?;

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
