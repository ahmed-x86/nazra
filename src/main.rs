use std::{
    cell::RefCell,
    env,
    ffi::OsString,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    process,
    rc::Rc,
};

use image::{DynamicImage, ImageDecoder, ImageReader};
use slint::SharedPixelBuffer;

mod webhooks;
use webhooks::Webhooks;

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

/// File name extensions of the formats `load_image` can open, in lower case.
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "apng", "jpg", "jpeg", "jpe", "gif", "webp", "bmp", "tif", "tiff", "tga", "ico",
    "qoi", "svg", "pnm", "pbm", "pgm", "ppm", "pam", "exr", "hdr",
];

fn has_image_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Find the picture before or after `path` in its folder. The folder is
/// scanned on every step so newly added or removed files are seen at once.
/// The order is by file name, ignoring case, and it wraps around at the ends.
fn neighbor(path: &Path, forward: bool) -> Option<PathBuf> {
    let dir = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|file| file.is_file() && has_image_extension(file))
        .collect();
    if files.len() < 2 {
        return None;
    }
    files.sort_by_cached_key(|file| {
        (
            file.file_name()
                .map(|name| name.to_string_lossy().to_lowercase()),
            file.clone(),
        )
    });
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let index = files.iter().position(|file| {
        std::fs::canonicalize(file).unwrap_or_else(|_| file.clone()) == target
    })?;
    let step = if forward { 1 } else { files.len() - 1 };
    Some(files[(index + step) % files.len()].clone())
}

/// Returns the image and its pixel size (width, height).
fn load_image(path: &Path) -> Result<(slint::Image, f32, f32), Box<dyn std::error::Error>> {
    let bytes = std::fs::read(path)?;

    // The `image` crate does not handle SVG, so let Slint render those.
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
    let looks_like_svg = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
        || head.trim_start().starts_with("<svg")
        || (head.trim_start().starts_with("<?xml") && head.contains("<svg"));
    if looks_like_svg {
        let image = slint::Image::load_from_svg_data(&bytes)?;
        let size = image.size();
        return Ok((image, size.width.max(1) as f32, size.height.max(1) as f32));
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
    Ok((slint::Image::from_rgba8(buffer), width as f32, height as f32))
}

/// Show one picture in the window and reset the zoom to fit.
fn show_picture(
    window: &MainWindow,
    path: &Path,
    webhooks: &Webhooks,
) -> Result<(), Box<dyn std::error::Error>> {
    let (picture, width, height) = load_image(path)?;
    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    window.set_image_width(width);
    window.set_image_height(height);
    window.set_zoom(1.0);
    window.set_picture(picture);
    window.set_has_picture(true);
    window.set_file_name(name.into());
    webhooks.image_opened(path, width, height);
    Ok(())
}

/// Open the previous or next picture in the folder of the current one.
/// A file that cannot be opened is reported and the current picture stays.
fn step_picture(
    window: &MainWindow,
    current: &RefCell<Option<PathBuf>>,
    forward: bool,
    webhooks: &Webhooks,
) {
    let Some(path) = current.borrow().clone() else {
        return;
    };
    let Some(next) = neighbor(&path, forward) else {
        return;
    };
    match show_picture(window, &next, webhooks) {
        Ok(()) => *current.borrow_mut() = Some(next),
        Err(error) => eprintln!("Failed to open image {}: {error}", next.display()),
    }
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

    let current = Rc::new(RefCell::new(Option::<PathBuf>::None));
    let webhooks = Webhooks::from_env();

    if let Some(path) = path {
        match show_picture(&window, &path, &webhooks) {
            Ok(()) => *current.borrow_mut() = Some(path),
            Err(error) => {
                eprintln!("Failed to open image {}: {error}", path.display());
                process::exit(1);
            }
        }
    }

    {
        let current = current.clone();
        let webhooks = webhooks.clone();
        let weak = window.as_weak();
        window.on_previous_requested(move || {
            if let Some(window) = weak.upgrade() {
                step_picture(&window, &current, false, &webhooks);
            }
        });
    }
    {
        let current = current.clone();
        let webhooks = webhooks.clone();
        let weak = window.as_weak();
        window.on_next_requested(move || {
            if let Some(window) = weak.upgrade() {
                step_picture(&window, &current, true, &webhooks);
            }
        });
    }

    window.run()?;
    Ok(())
}
