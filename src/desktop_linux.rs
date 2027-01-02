//! The Linux implementation of the menu bar's desktop integration: `.desktop`
//! files, xdg-mime, xdg-user-dir, xdg-email and CUPS (`lpstat` / `lp`).
//! Selected by `desktop.rs` on every target except Windows; see
//! `desktop_windows.rs` for that one's equivalents, which export the exact
//! same functions so the rest of the program never has to know which OS it
//! is running on.

use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::BufReader,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use image::ImageReader;

/// Must match the desktop entry file name (`<APP_ID>.desktop`) and main.rs.
const APP_ID: &str = "io.github.ahmed_x86.Nazra";

#[derive(Clone)]
pub struct App {
    /// Desktop file name, e.g. `gimp.desktop`.
    pub id: String,
    pub name: String,
    exec: String,
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// `$XDG_DATA_HOME/applications` first, then every `XDG_DATA_DIRS` entry.
fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let data_home = env_path("XDG_DATA_HOME").or_else(|| {
        env_path("HOME").map(|home| home.join(".local/share"))
    });
    if let Some(home) = data_home {
        dirs.push(home.join("applications"));
    }
    let data_dirs = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    for entry in data_dirs.split(':').filter(|entry| !entry.is_empty()) {
        dirs.push(PathBuf::from(entry).join("applications"));
    }
    dirs
}

fn local_suffixes() -> Vec<String> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| env::var(name).ok().filter(|value| !value.is_empty()));
    let Some(locale) = locale else {
        return Vec::new();
    };
    let mut suffixes = Vec::new();
    let no_modifier = locale.split('@').next().unwrap_or(&locale);
    if let Some(lang) = no_modifier.split('_').next() {
        suffixes.push(lang.to_string());
    }
    let no_encoding = no_modifier.split('.').next().unwrap_or(no_modifier);
    if no_encoding != no_modifier && !suffixes.contains(&no_encoding.to_string()) {
        suffixes.push(no_encoding.to_string());
    }
    if locale != no_encoding && !suffixes.contains(&locale) {
        suffixes.push(locale);
    }
    suffixes
}

/// The keys of one `[Desktop Entry]` group.
fn read_entry(path: &Path) -> Option<BTreeMap<String, String>> {
    let text = fs::read_to_string(path).ok()?;
    let mut keys = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            continue;
        }
        if !inside || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            keys.insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    Some(keys)
}

fn localized_name(keys: &BTreeMap<String, String>) -> Option<String> {
    for suffix in local_suffixes() {
        if let Some(name) = keys.get(&format!("Name[{suffix}]")).filter(|name| !name.is_empty()) {
            return Some(name.clone());
        }
    }
    keys.get("Name").filter(|name| !name.is_empty()).cloned()
}

fn collect_desktop_files(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if kind.is_dir() {
            // Subdirectories become part of the desktop id (`kde-foo.desktop`).
            collect_desktop_files(&path, &format!("{prefix}{name}-"), out);
        } else if kind.is_file() && name.ends_with(".desktop") && !name.starts_with('.') {
            out.push((format!("{prefix}{name}"), path));
        }
    }
}

fn mime_list(keys: &BTreeMap<String, String>) -> Vec<String> {
    keys.get("MimeType")
        .map(|value| {
            value
                .split(';')
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Every installed application that declares `mime` in its `MimeType=` field.
/// Entries in the user's own `applications` folder override the system ones.
pub fn apps_for_mime(mime: &str) -> Vec<App> {
    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();
    let dirs = application_dirs();
    // System folders first, the user's folder last so that it wins.
    for dir in dirs.iter().rev() {
        let mut found = Vec::new();
        collect_desktop_files(dir, "", &mut found);
        for (id, path) in found {
            if id != format!("{APP_ID}.desktop") {
                files.insert(id, path);
            }
        }
    }
    let mut apps: Vec<App> = Vec::new();
    for (id, path) in files {
        let Some(keys) = read_entry(&path) else { continue };
        if keys.get("Type").map(String::as_str) != Some("Application") {
            continue;
        }
        if keys.get("Hidden").map(String::as_str) == Some("true")
            || keys.get("NoDisplay").map(String::as_str) == Some("true")
            || keys.get("Terminal").map(String::as_str) == Some("true")
        {
            continue;
        }
        if !mime_list(&keys).iter().any(|item| item == mime) {
            continue;
        }
        let Some(exec) = keys.get("Exec").filter(|exec| !exec.is_empty()).cloned() else {
            continue;
        };
        let Some(name) = localized_name(&keys) else { continue };
        apps.push(App { id, name, exec });
    }
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
    apps
}

/// Split an `Exec=` value into words, following the Desktop Entry spec.
fn split_exec(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut has_word = false;
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                has_word = true;
                while let Some(inner) = chars.next() {
                    match inner {
                        '"' => break,
                        '\\' => {
                            if let Some(next) = chars.next() {
                                word.push(next);
                            }
                        }
                        other => word.push(other),
                    }
                }
            }
            '\'' => {
                has_word = true;
                for inner in chars.by_ref() {
                    if inner == '\'' {
                        break;
                    }
                    word.push(inner);
                }
            }
            '\\' => {
                has_word = true;
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            c if c.is_whitespace() => {
                if has_word {
                    words.push(std::mem::take(&mut word));
                    has_word = false;
                }
            }
            c => {
                has_word = true;
                word.push(c);
            }
        }
    }
    if has_word {
        words.push(word);
    }
    words
}

fn build_command(app: &App, path: &Path) -> Option<(String, Vec<String>)> {
    let path = path.to_string_lossy();
    let mut args: Vec<String> = Vec::new();
    for word in split_exec(&app.exec) {
        if word == "%i" || word == "%c" || word == "%k" {
            continue;
        }
        let mut out = String::new();
        let mut chars = word.chars().peekable();
        let mut dropped = false;
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('%') => out.push('%'),
                Some('f' | 'u' | 'F' | 'U') => out.push_str(&path),
                Some('i' | 'c' | 'k' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm') => {}
                Some(_) | None => {}
            }
        }
        if out.is_empty() {
            dropped = true;
        }
        if !dropped {
            args.push(out);
        }
    }
    let program = args.first()?.clone();
    Some((program, args.split_off(1)))
}

/// Start an installed application with the picture as its argument. This
/// only opens the picture; it never changes the default program.
pub fn launch(app: &App, path: &Path) -> Result<(), String> {
    let Some((program, args)) = build_command(app, path) else {
        return Err(format!("Cannot run the command of {}", app.name));
    };
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Cannot start {}: {error}", app.name))
}

/// True when CUPS knows at least one printer (`lpstat -p`).
pub fn has_printer() -> bool {
    let Ok(output) = Command::new("lpstat")
        .arg("-p")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    output.status.success()
        && String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line.trim_start().starts_with("printer "))
}

/// Send the picture to the default printer through CUPS.
pub fn print(path: &Path) -> Result<(), String> {
    let output = Command::new("lp")
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Cannot run lp: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if text.is_empty() {
        "lp failed".to_string()
    } else {
        text
    })
}

/// Ask the user for a picture with the desktop's file dialog. `Ok(None)`
/// means the dialog was cancelled.
fn run_picker(program: &str, args: &[&str]) -> Option<Result<Option<PathBuf>, String>> {
    let output = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(output) => output,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => return Some(Err(format!("Cannot run {program}: {error}"))),
    };
    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Some(Ok((!text.is_empty()).then(|| PathBuf::from(text))));
    }
    // Exit code 1 is how the dialogs report a cancel.
    if output.status.code() == Some(1) {
        return Some(Ok(None));
    }
    let text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Some(Err(if text.is_empty() {
        format!("{program} failed")
    } else {
        text
    }))
}

pub fn pick_image() -> Result<Option<PathBuf>, String> {
    let dir = pictures_dir();
    let dir_text = format!("{}/", dir.display());
    let title = "Open image";
    const FILTER: &str =
        "Images | *.png *.jpg *.jpeg *.webp *.bmp *.gif *.tif *.tiff *.svg *.avif *.ico";
    let filename = format!("--filename={dir_text}");
    let file_filter = format!("--file-filter={FILTER}");
    if let Some(result) = run_picker(
        "zenity",
        &["--file-selection", "--title=Open image", &filename, &file_filter],
    ) {
        return result;
    }
    if let Some(result) = run_picker(
        "yad",
        &["--file-selection", "--title", title, "--filename", &dir_text, &file_filter],
    ) {
        return result;
    }
    if let Some(result) = run_picker(
        "kdialog",
        &[
            "--title",
            title,
            "--getopenfilename",
            &dir.display().to_string(),
            "Images (*.png *.jpg *.jpeg *.webp *.bmp *.gif *.tif *.tiff *.svg)",
        ],
    ) {
        return result;
    }
    Err("No file dialog found. Install zenity, yad or kdialog.".to_string())
}

/// Open the desktop's mail program with the picture attached.
pub fn email(path: &Path) -> Result<(), String> {
    Command::new("xdg-email")
        .arg("--attach")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Cannot run xdg-email: {error}"))
}

/// `xdg-user-dir PICTURES`, with the XDG spec fallback `$HOME/Pictures`.
pub fn pictures_dir() -> PathBuf {
    if let Ok(output) = Command::new("xdg-user-dir")
        .arg("PICTURES")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        if output.status.success() {
            let dir = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !dir.is_empty() {
                return PathBuf::from(dir);
            }
        }
    }
    let home = env_path("HOME").unwrap_or_default();
    let pictures = home.join("Pictures");
    if pictures.is_dir() {
        pictures
    } else {
        home
    }
}

/// Copy the already-decoded RGBA picture to the clipboard by piping a PNG
/// encoding of it into `wl-copy` (Wayland) or `xclip` (X11), whichever is
/// available — there is no single clipboard API on Linux the way Win32
/// has one, so this shells out the same way the rest of this file does
/// for printing, email and the file picker.
pub fn copy_image_to_clipboard(rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
    use std::io::Write;

    let pixel_count = (width as usize) * (height as usize);
    if rgba.len() < pixel_count * 4 {
        return Err("Image buffer is smaller than width*height*4".to_string());
    }
    let mut png_bytes: Vec<u8> = Vec::new();
    {
        let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
        image::ImageEncoder::write_image(encoder, rgba, width, height, image::ExtendedColorType::Rgba8)
            .map_err(|error| format!("Cannot encode the picture as PNG: {error}"))?;
    }

    let attempts: &[(&str, &[&str])] = &[
        ("wl-copy", &["--type", "image/png"]),
        ("xclip", &["-selection", "clipboard", "-t", "image/png"]),
    ];
    for (program, args) in attempts {
        let child = Command::new(program)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("Cannot run {program}: {error}")),
        };
        if let Some(mut stdin) = child.stdin.take() {
            if stdin.write_all(&png_bytes).is_err() {
                continue;
            }
        }
        drop(child.stdin.take());
        match child.wait() {
            Ok(status) if status.success() => return Ok(()),
            _ => continue,
        }
    }
    Err("No clipboard tool found. Install wl-clipboard (wl-copy) or xclip.".to_string())
}

/// The MIME type of the picture, from its contents (not the extension).
pub fn mime_for(path: &Path) -> String {
    if crate::decode::is_svg(path) {
        return "image/svg+xml".to_string();
    }
    let Ok(file) = File::open(path) else {
        return "image/png".to_string();
    };
    match ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.format())
    {
        Some(format) => format.to_mime_type().to_string(),
        None => "image/png".to_string(),
    }
}

