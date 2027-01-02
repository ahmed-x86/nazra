use std::{
    cell::RefCell,
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process,
    sync::Arc,
};

mod decode;
mod desktop;
mod diskcache;
mod folder;
mod info;
mod loader;
mod raw;
mod trim;
mod webhooks;

use folder::Folder;
use loader::{Loader, Payload, Shot};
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
    path_from_bytes(percent_decode(rest))
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(OsString::from_vec(bytes))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    let text = String::from_utf8_lossy(&bytes);
    // `file:///C:/path` leaves a leading `/` before the drive letter.
    let trimmed = match text.as_bytes() {
        [b'/', _, b':', ..] => &text[1..],
        _ => &text,
    };
    PathBuf::from(trimmed)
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

/// Everything the UI thread knows about what is on screen. Results from the
/// loader threads arrive through the event loop and read it from here.
struct View {
    /// The picture the window shows or is waiting for.
    current: Option<PathBuf>,
    /// 0 = nothing shown yet for `current`, 1 = preview, 2 = full picture.
    shown: u8,
    ever_shown: bool,
    /// A picture given on the command line that cannot be opened ends the
    /// program with an error, as long as the user has not moved on.
    exit_on_error: bool,
    folder: Folder,
    loader: Option<Arc<Loader>>,
    webhooks: Option<Webhooks>,
    /// MIME type the `apps` list in the window was built for.
    mime: Option<String>,
    /// How many quarter turns clockwise the user added with the rotate
    /// buttons. The pixels themselves are not cached here a second time: the
    /// loader already keeps the one copy that matters, and rotating re-reads
    /// it from there, fresh, each time.
    turns: u8,
}

thread_local! {
    static VIEW: RefCell<View> = const {
        RefCell::new(View {
            current: None,
            shown: 0,
            ever_shown: false,
            exit_on_error: false,
            folder: Folder::new(),
            loader: None,
            webhooks: None,
            mime: None,
            turns: 0,
        })
    };
}

/// Make a path absolute without resolving the file itself, so that the
/// folder listing (which uses the real folder) finds it again.
fn absolute(path: PathBuf) -> PathBuf {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return path;
    };
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    match std::fs::canonicalize(parent) {
        Ok(parent) => parent.join(name),
        Err(_) => env::current_dir().map_or(path.clone(), |cwd| cwd.join(&path)),
    }
}

/// Show `path`: immediately from the RAM cache if it is there, otherwise as
/// soon as the loader delivers a preview or the full picture.
fn open(window: &MainWindow, path: PathBuf) {
    let loader = VIEW.with_borrow_mut(|view| {
        view.current = Some(path.clone());
        view.shown = 0;
        view.turns = 0;
        view.loader.clone()
    });
    let Some(loader) = loader else { return };

    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    window.set_file_name(name.into());
    window.set_zoom_open(false);
    refresh_apps(window, false);

    match loader.want(&path) {
        Some(shot) => apply(window, &path, shot),
        // Keep the old picture on screen until the new one is ready, but do
        // not show "No image opened" while the very first one loads.
        None if !window.get_has_picture() => window.set_loading(true),
        None => {}
    }

    // Only now look at the folder, so decoding has already started.
    let (previous, next) = VIEW.with_borrow_mut(|view| view.folder.neighbors(&path));
    let neighbors: Vec<PathBuf> = [next, previous].into_iter().flatten().collect();
    loader.prefetch(&path, &neighbors);
}

/// Put a delivered picture in the window, unless it is out of date: the user
/// moved to another picture, or a better copy of this one is already shown.
fn apply(window: &MainWindow, path: &Path, shot: Shot) {
    let rank = shot.quality as u8;
    let wanted = VIEW.with_borrow(|view| view.current.as_deref() == Some(path) && rank > view.shown);
    if !wanted {
        return;
    }
    let (image, width, height) = match shot.payload {
        Payload::Raster(pixels) => {
            let turns = VIEW.with_borrow(|view| view.turns);
            let pixels = rotated(&pixels, turns);
            let (width, height) = (pixels.width() as f32, pixels.height() as f32);
            (slint::Image::from_rgba8(pixels), width, height)
        }
        Payload::Svg(bytes) => match slint::Image::load_from_svg_data(&bytes) {
            Ok(image) => {
                let size = image.size();
                (image, size.width.max(1) as f32, size.height.max(1) as f32)
            }
            Err(error) => {
                fail(window, path, &error.to_string());
                return;
            }
        },
    };
    let (first, webhooks) = VIEW.with_borrow_mut(|view| {
        let first = view.shown == 0;
        view.shown = rank;
        view.ever_shown = true;
        (first, view.webhooks.clone())
    });
    window.set_image_width(width);
    window.set_image_height(height);
    if first {
        // A new picture starts fitted; the full version that replaces its
        // preview keeps whatever zoom the user chose in the meantime.
        window.set_zoom(1.0);
        window.set_pan_x(0.0);
        window.set_pan_y(0.0);
        window.set_has_picture(true);
        window.set_loading(false);
    }
    window.set_picture(image);
    if first {
        refresh_info(window);
    }
    if first {
        if let Some(webhooks) = webhooks {
            webhooks.image_opened(path, width, height);
        }
    }
}

/// Turn pixels by `turns` quarter turns clockwise.
fn rotated(pixels: &decode::Pixels, turns: u8) -> decode::Pixels {
    let mut out = pixels.clone();
    for _ in 0..turns % 4 {
        out = decode::rotate90(&out, true);
    }
    out
}

/// Rotate the picture on screen; `direction` is 1 (clockwise) or -1. Reads
/// the unrotated pixels back from the loader's own cache rather than keeping
/// a second copy in `View` just for this rare action.
fn rotate(window: &MainWindow, direction: i32) {
    let Some((path, loader)) = VIEW.with_borrow(|view| {
        Some((view.current.clone()?, view.loader.clone()?))
    }) else {
        return;
    };
    let Some(source) = loader.cached_pixels(&path) else {
        return;
    };
    let turns = VIEW.with_borrow_mut(|view| {
        view.turns = match direction {
            1 => (view.turns + 1) % 4,
            _ => (view.turns + 3) % 4,
        };
        view.turns
    });
    let pixels = rotated(&source, turns);
    window.set_image_width(pixels.width() as f32);
    window.set_image_height(pixels.height() as f32);
    window.set_picture(slint::Image::from_rgba8(pixels));
}

/// Fill the information panel for the current picture.
fn refresh_info(window: &MainWindow) {
    if !window.get_info_open() {
        return;
    }
    let path = VIEW.with_borrow(|view| view.current.clone());
    let rows = path
        .map(|path| {
            let size = (window.get_image_width() as u32, window.get_image_height() as u32);
            info::gather(&path, size)
        })
        .unwrap_or_default();
    let model: Vec<InfoRow> = rows
        .into_iter()
        .map(|row| InfoRow {
            label: row.label.into(),
            value: row.value.into(),
        })
        .collect();
    window.set_info_rows(slint::ModelRc::new(slint::VecModel::from(model)));
}

/// A picture could not be opened.
fn fail(window: &MainWindow, path: &Path, error: &str) {
    let (is_current, shown, exit) = VIEW.with_borrow(|view| {
        (
            view.current.as_deref() == Some(path),
            view.shown,
            view.exit_on_error && !view.ever_shown,
        )
    });
    if !is_current {
        return;
    }
    eprintln!("Failed to open image {}: {error}", path.display());
    if exit {
        process::exit(1);
    }
    // A shown preview is better than nothing if only the full decode failed.
    if shown == 0 {
        window.set_picture(slint::Image::default());
        window.set_has_picture(false);
        window.set_loading(false);
        window.set_message("Cannot open this image".into());
    }
}

/// Open the previous or next picture in the folder of the current one.
fn step(window: &MainWindow, forward: bool) {
    let target = VIEW.with_borrow_mut(|view| {
        view.exit_on_error = false;
        let current = view.current.clone()?;
        let (previous, next) = view.folder.neighbors(&current);
        if forward {
            next
        } else {
            previous
        }
    });
    if let Some(target) = target {
        open(window, target);
    }
}

/// Back to the empty window.
fn clear(window: &MainWindow) {
    let loader = VIEW.with_borrow_mut(|view| {
        view.current = None;
        view.shown = 0;
        view.loader.clone()
    });
    if let Some(loader) = loader {
        loader.clear();
    }
    window.set_picture(slint::Image::default());
    window.set_has_picture(false);
    window.set_loading(false);
    window.set_file_name("".into());
    window.set_message("No image opened".into());
    window.set_zoom_open(false);
    window.set_pan_x(0.0);
    window.set_pan_y(0.0);
    VIEW.with_borrow_mut(|view| {
        view.mime = None;
        view.turns = 0;
    });
    refresh_apps(window, true);
    refresh_info(window);
}

fn current_path() -> Option<PathBuf> {
    VIEW.with_borrow(|view| view.current.clone())
}

fn notice(window: &MainWindow, text: &str) {
    window.set_notice(text.into());
}

/// Rebuild the list of installed programs that can open the current picture.
/// The `.desktop` files are read again only when the picture's MIME type
/// changed or when a menu asks for a fresh list (`force`).
fn refresh_apps(window: &MainWindow, force: bool) {
    let Some(path) = current_path() else {
        VIEW.with_borrow_mut(|view| view.mime = None);
        window.set_apps(slint::ModelRc::new(slint::VecModel::<AppItem>::from(
            Vec::<AppItem>::new(),
        )));
        return;
    };
    let mime = desktop::mime_for(&path);
    let same = VIEW.with_borrow(|view| view.mime.as_deref() == Some(mime.as_str()));
    if same && !force {
        return;
    }
    VIEW.with_borrow_mut(|view| view.mime = Some(mime.clone()));
    let apps = desktop::apps_for_mime(&mime);
    let model: Vec<AppItem> = apps
        .iter()
        .map(|app| AppItem {
            id: app.id.clone().into(),
            name: app.name.clone().into(),
        })
        .collect();
    window.set_apps(slint::ModelRc::new(slint::VecModel::from(model)));
}

fn app_by_id(mime: &str, id: &str) -> Option<desktop::App> {
    desktop::apps_for_mime(mime).into_iter().find(|app| app.id == id)
}

/// Move the current picture to the trash at once, then show the next one.
fn trash_current(window: &MainWindow) {
    let Some((path, next, loader, webhooks)) = VIEW.with_borrow_mut(|view| {
        view.exit_on_error = false;
        let path = view.current.clone()?;
        let (_, next) = view.folder.neighbors(&path);
        Some((path, next, view.loader.clone()?, view.webhooks.clone()))
    }) else {
        return;
    };
    // Before the move: the disk cache key needs the file's metadata.
    loader.discard(&path);
    if let Err(error) = trash::delete(&path) {
        eprintln!("Failed to move {} to the trash: {error}", path.display());
        return;
    }
    if let Some(webhooks) = webhooks {
        webhooks.image_trashed(&path);
    }
    VIEW.with_borrow_mut(|view| view.folder.invalidate());
    match next {
        Some(next) => open(window, next),
        None => clear(window),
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

    let path = path.map(absolute);
    if let Some(path) = &path {
        if !path.is_file() {
            eprintln!("Failed to open image {}: no such file", path.display());
            process::exit(1);
        }
    }

    let window = MainWindow::new()?;
    // Needs the platform that `MainWindow::new()` just initialised, and has
    // to run before the window is shown.
    slint::set_xdg_app_id(APP_ID)?;

    VIEW.with_borrow_mut(|view| {
        view.loader = Some(Loader::start(window.as_weak()));
        view.webhooks = Some(Webhooks::from_env());
        view.exit_on_error = path.is_some();
    });

    // The window appears at once; the picture follows as soon as it is ready.
    if let Some(path) = path {
        open(&window, path);
    }

    {
        let weak = window.as_weak();
        window.on_previous_requested(move || {
            if let Some(window) = weak.upgrade() {
                step(&window, false);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_next_requested(move || {
            if let Some(window) = weak.upgrade() {
                step(&window, true);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_trash_requested(move || {
            if let Some(window) = weak.upgrade() {
                trash_current(&window);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_rotate_requested(move |direction| {
            if let Some(window) = weak.upgrade() {
                rotate(&window, direction);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_open_file_requested(move || {
            let weak = weak.clone();
            std::thread::spawn(move || match desktop::pick_image() {
                Ok(Some(path)) => {
                    let _ = weak.upgrade_in_event_loop(move |window| {
                        open(&window, absolute(path));
                    });
                }
                Ok(None) => {}
                Err(error) => {
                    eprintln!("{error}");
                    let _ = weak.upgrade_in_event_loop(move |window| {
                        notice(&window, &error);
                    });
                }
            });
        });
    }

    {
        let weak = window.as_weak();
        window.on_info_requested(move || {
            if let Some(window) = weak.upgrade() {
                refresh_info(&window);
            }
        });
    }

    window.set_has_printer(desktop::has_printer());

    {
        let weak = window.as_weak();
        window.on_menu_opened(move |_menu| {
            if let Some(window) = weak.upgrade() {
                window.set_has_printer(desktop::has_printer());
                refresh_apps(&window, true);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_print_requested(move || {
            if let Some(window) = weak.upgrade() {
                let Some(path) = current_path() else { return };
                match desktop::print(&path) {
                    Ok(()) => notice(&window, "Sent to the printer"),
                    Err(error) => {
                        eprintln!("Failed to print {}: {error}", path.display());
                        notice(&window, &format!("Cannot print: {error}"));
                    }
                }
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_open_with_requested(move |id| {
            if let Some(window) = weak.upgrade() {
                let Some(path) = current_path() else { return };
                let mime = desktop::mime_for(&path);
                match app_by_id(&mime, &id) {
                    Some(app) => {
                        if let Err(error) = desktop::launch(&app, &path) {
                            eprintln!("{error}");
                            notice(&window, &error);
                        }
                    }
                    None => notice(&window, "The program is no longer installed"),
                }
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_email_requested(move || {
            if let Some(window) = weak.upgrade() {
                let Some(path) = current_path() else { return };
                if let Err(error) = desktop::email(&path) {
                    eprintln!("{error}");
                    notice(&window, &error);
                }
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_copy_image_requested(move || {
            if let Some(window) = weak.upgrade() {
                // Reads the picture's current, already-rotated pixels the
                // same way rotate() does: from the loader's own cache, with
                // today's turn count applied, rather than keeping a second
                // copy in View just for this.
                let Some((path, loader)) = VIEW.with_borrow(|view| {
                    Some((view.current.clone()?, view.loader.clone()?))
                }) else {
                    return;
                };
                let Some(source) = loader.cached_pixels(&path) else {
                    notice(&window, "No picture to copy yet");
                    return;
                };
                let turns = VIEW.with_borrow(|view| view.turns);
                let pixels = rotated(&source, turns);
                match desktop::copy_image_to_clipboard(
                    pixels.as_bytes(),
                    pixels.width(),
                    pixels.height(),
                ) {
                    Ok(()) => notice(&window, "Copied the picture"),
                    Err(error) => {
                        eprintln!("Failed to copy the picture: {error}");
                        notice(&window, &format!("Cannot copy: {error}"));
                    }
                }
            }
        });
    }
    window.on_exit_requested(|| {
        let _ = slint::quit_event_loop();
    });
    {
        let weak = window.as_weak();
        window.on_fullscreen_requested(move |on| {
            if let Some(window) = weak.upgrade() {
                window.window().set_fullscreen(on);
            }
        });
    }

    window.run()?;
    Ok(())
}
