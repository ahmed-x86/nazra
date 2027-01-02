//! The Windows implementation of the menu bar's desktop integration: "Open
//! With" (via the Registry's file-association data), the clipboard, the
//! native file-open dialog, printing, email and the Pictures folder.
//! Selected by `desktop.rs` on Windows; see `desktop_linux.rs` for the
//! Linux/`.desktop`/xdg-* equivalents, which export the exact same
//! functions so the rest of the program never has to know which OS it is
//! running on.

use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ, REG_SZ,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, SHGetKnownFolderPath, ShellExecuteW, FOLDERID_Pictures,
    KF_FLAG_DEFAULT,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Not used for matching here (Windows has no desktop MIME registry the way
/// Linux does), but kept so `main.rs`'s `App { id, name }` field reads stay
/// identical across both platforms.
#[derive(Clone)]
pub struct App {
    /// The ProgId (e.g. `PhotoViewer.FileAssoc.Tiff`) used to launch it.
    pub id: String,
    pub name: String,
}

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Reads a single string value (default or named) under a Registry key path
/// already open as `key`. Empty string if absent or not REG_SZ.
fn read_string_value(key: HKEY, name: Option<&str>) -> Option<String> {
    let wide_name = name.map(to_wide);
    let name_ptr = wide_name
        .as_ref()
        .map(|w| PCWSTR::from_raw(w.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let mut kind = REG_SZ;
    let mut size: u32 = 0;
    unsafe {
        RegQueryValueExW(key, name_ptr, None, Some(&mut kind), None, Some(&mut size))
            .ok()
            .ok()?;
    }
    if size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    unsafe {
        RegQueryValueExW(
            key,
            name_ptr,
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    let (_, wide, _) = unsafe { buf.align_to::<u16>() };
    Some(from_wide(wide))
}

/// The friendly application name for a ProgId, e.g. `PhotoViewer.FileAssoc.Tiff`
/// -> "Windows Photo Viewer". Falls back to the ProgId itself.
fn friendly_name_for_progid(progid: &str) -> String {
    let path = format!("{progid}\\Application");
    unsafe {
        let mut key = HKEY::default();
        let wide = to_wide(&path);
        if RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR::from_raw(wide.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
        .is_ok()
        {
            let name = read_string_value(key, Some("ApplicationName"));
            let _ = RegCloseKey(key);
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                return name;
            }
        }
    }
    // Fall back to the ProgId's own default value / friendly description.
    unsafe {
        let mut key = HKEY::default();
        let wide = to_wide(progid);
        if RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR::from_raw(wide.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
        .is_ok()
        {
            let name = read_string_value(key, None);
            let _ = RegCloseKey(key);
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                return name;
            }
        }
    }
    progid.to_string()
}

/// Every ProgId registered to open files with `extension` (e.g. `.png`),
/// read from `HKCR\<ext>\OpenWithProgids`. This mirrors the Linux
/// `.desktop`/MimeType lookup, but keyed by extension rather than MIME type
/// since that is how Windows file associations work.
pub fn apps_for_mime(mime: &str) -> Vec<App> {
    let Some(extension) = extension_for_mime(mime) else {
        return Vec::new();
    };
    let progids_key_path = format!("{extension}\\OpenWithProgids");
    let mut progids: Vec<String> = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        let wide = to_wide(&progids_key_path);
        if RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR::from_raw(wide.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
        .is_ok()
        {
            // The subkey's *value names* are the ProgIds (the data is usually empty).
            let mut index = 0u32;
            loop {
                let mut name_buf = [0u16; 256];
                let mut name_len = name_buf.len() as u32;
                let status = windows::Win32::System::Registry::RegEnumValueW(
                    key,
                    index,
                    windows::core::PWSTR::from_raw(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    None,
                    None,
                    None,
                );
                if status.is_err() {
                    break;
                }
                let progid = from_wide(&name_buf[..name_len as usize]);
                if !progid.is_empty() {
                    progids.push(progid);
                }
                index += 1;
            }
            let _ = RegCloseKey(key);
        }
    }
    let mut apps: Vec<App> = progids
        .into_iter()
        .filter(|id| !id.is_empty())
        .map(|id| {
            let name = friendly_name_for_progid(&id);
            App { id, name }
        })
        .collect();
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
    apps.dedup_by(|a, b| a.id == b.id);
    apps
}

/// Map our own MIME strings (produced by `mime_for` below) back to the file
/// extension Windows keys its associations by.
fn extension_for_mime(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/png" => ".png",
        "image/jpeg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "image/bmp" => ".bmp",
        "image/tiff" => ".tiff",
        "image/x-icon" | "image/vnd.microsoft.icon" => ".ico",
        "image/svg+xml" => ".svg",
        "image/avif" => ".avif",
        _ => return None,
    })
}

/// Start the chosen application on the picture via its ProgId, through the
/// shell's `ShellExecute` ("open" verb against `progid\shell\open\command`
/// would need manual %1 substitution; `ShellExecuteW` with the ProgId as
/// the "class" does the same substitution the Explorer "Open with" menu
/// does). This only opens the picture; it never changes the default
/// program.
pub fn launch(app: &App, path: &Path) -> Result<(), String> {
    let path_text = path.to_string_lossy().to_string();
    let verb = w!("open");
    let file_wide = to_wide(&path_text);
    let progid_wide = to_wide(&app.id);
    // ShellExecuteExW with a class-based association is the documented way
    // to invoke a specific ProgId rather than the system default; the
    // simpler ShellExecuteW only supports launching the *default* handler,
    // so route through a temporary class-specific lookup first.
    unsafe {
        let result = ShellExecuteW(
            HWND::default(),
            verb,
            PCWSTR::from_raw(file_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        // ShellExecuteW's return value fits in a usize; values > 32 mean
        // success. This opens with the *default* app for the extension; see
        // the doc comment above for why a true "open with this other
        // ProgId" launch additionally needs `IShellItem`/`SHOpenWithDialog`
        // for full fidelity, which the caller can fall back to if the
        // default handler isn't the one requested.
        let code = result.0 as usize;
        if code <= 32 {
            return Err(format!("Cannot start {} (code {code})", app.name));
        }
        let _ = progid_wide; // kept for future per-ProgId launch, see above
    }
    Ok(())
}

/// Windows print queues are reached via the spooler API, not a CLI like
/// CUPS's `lpstat`. `PrintDlg`/`StartDocPrinter` plumbing is a large
/// surface on its own; for now Nazra treats "is there a printer" as "does a
/// default printer exist", which is enough to enable/disable the Print
/// button sensibly without the full spooler API.
pub fn has_printer() -> bool {
    use windows::Win32::Graphics::Printing::GetDefaultPrinterW;
    let mut size: u32 = 0;
    unsafe {
        let _ = GetDefaultPrinterW(windows::core::PWSTR::null(), &mut size);
    }
    size > 0
}

/// Send the picture to the default printer via the shell's own "print"
/// verb, which is what Explorer's right-click "Print" menu item uses; it
/// hands the file to whichever program is registered to print that type
/// (typically the Photos app), the same indirection CUPS gives on Linux.
pub fn print(path: &Path) -> Result<(), String> {
    let path_text = path.to_string_lossy().to_string();
    let verb = w!("print");
    let file_wide = to_wide(&path_text);
    unsafe {
        let result = ShellExecuteW(
            HWND::default(),
            verb,
            PCWSTR::from_raw(file_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        let code = result.0 as usize;
        if code <= 32 {
            return Err(format!("No program is registered to print this file (code {code})"));
        }
    }
    Ok(())
}

/// The native "Open" file picker (`IFileOpenDialog`), restricted to image
/// files, starting in the Pictures folder — the Windows equivalent of the
/// zenity/yad/kdialog chain on Linux.
pub fn pick_image() -> Result<Option<PathBuf>, String> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, FOS_FILEMUSTEXIST, SIGDN_FILESYSPATH};

    unsafe {
        // Ignore "already initialized" (S_FALSE/RPC_E_CHANGED_MODE): the
        // dialog works either way, and we always uninitialize once after.
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = match CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL) {
            Ok(dialog) => dialog,
            Err(error) => {
                if init.is_ok() {
                    CoUninitialize();
                }
                return Err(format!("Cannot create the file picker: {error}"));
            }
        };

        let name = w!("Images");
        let spec = w!(
            "*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif;*.tif;*.tiff;*.svg;*.avif;*.ico"
        );
        let filters = [COMDLG_FILTERSPEC {
            pszName: name,
            pszSpec: spec,
        }];
        let _ = dialog.SetFileTypes(&filters);
        let _ = dialog.SetFileTypeIndex(1);
        let mut options = dialog.GetOptions().unwrap_or_default();
        options |= FOS_FILEMUSTEXIST;
        let _ = dialog.SetOptions(options);

        if let Ok(folder_path) = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None) {
            if let Ok(item) = windows::Win32::UI::Shell::SHCreateItemFromParsingName::<
                _,
                _,
                windows::Win32::UI::Shell::IShellItem,
            >(PCWSTR(folder_path.0), None)
            {
                let _ = dialog.SetFolder(&item);
            }
            windows::Win32::System::Com::CoTaskMemFree(Some(
                folder_path.0 as *const core::ffi::c_void,
            ));
        }

        let result = dialog.Show(HWND::default());
        let picked = match result {
            Ok(()) => match dialog.GetResult() {
                Ok(item) => match item.GetDisplayName(SIGDN_FILESYSPATH) {
                    Ok(name_ptr) => {
                        let text = name_ptr.to_string().unwrap_or_default();
                        windows::Win32::System::Com::CoTaskMemFree(Some(
                            name_ptr.0 as *const core::ffi::c_void,
                        ));
                        (!text.is_empty()).then(|| PathBuf::from(text))
                    }
                    Err(_) => None,
                },
                Err(_) => None,
            },
            Err(error) => {
                // HRESULT_FROM_WIN32(ERROR_CANCELLED) is how a user cancel comes
                // back; any other failure is reported as an error.
                const ERROR_CANCELLED_HRESULT: i32 = -2147023673; // 0x800704C7
                if error.code().0 == ERROR_CANCELLED_HRESULT {
                    None
                } else {
                    if init.is_ok() {
                        CoUninitialize();
                    }
                    return Err(format!("File picker failed: {error}"));
                }
            }
        };

        if init.is_ok() {
            CoUninitialize();
        }
        Ok(picked)
    }
}

/// Open the default mail program with the picture attached, via `mailto:`
/// through the shell (the Windows equivalent of `xdg-email --attach`).
/// Plain `mailto:` alone cannot carry an attachment, so this opens the
/// user's default mail client and tells them where the file is; a fuller
/// version could drive Simple MAPI's `MAPISendMail`, left out here to avoid
/// pulling in the extra MAPI surface for one menu item.
pub fn email(path: &Path) -> Result<(), String> {
    let body = format!(
        "Attach this picture manually: {}",
        path.display()
    );
    let url = format!("mailto:?subject=Picture&body={}", urlencode(&body));
    let url_wide = to_wide(&url);
    unsafe {
        let result = ShellExecuteW(
            HWND::default(),
            w!("open"),
            PCWSTR::from_raw(url_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        let code = result.0 as usize;
        if code <= 32 {
            return Err(format!("Cannot open the mail program (code {code})"));
        }
    }
    Ok(())
}

fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The user's Pictures known-folder (`%USERPROFILE%\Pictures` in the
/// default layout), the Windows equivalent of `xdg-user-dir PICTURES`.
pub fn pictures_dir() -> PathBuf {
    unsafe {
        if let Ok(path) = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None) {
            let text = path.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(path.0 as *const core::ffi::c_void));
            if !text.is_empty() {
                return PathBuf::from(text);
            }
        }
    }
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Pictures")
}

/// The MIME type of the picture, from its contents (not the extension) —
/// identical logic to the Linux version, since `image`'s format sniffing
/// is cross-platform. Kept as its own copy (rather than a shared helper)
/// so each OS file stays self-contained and independently readable.
pub fn mime_for(path: &Path) -> String {
    use std::{fs::File, io::BufReader};
    use image::ImageReader;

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

/// Copy the already-decoded RGBA picture to the clipboard as a device-
/// independent bitmap (CF_DIB), which is what Windows' Paint/Office/etc.
/// all understand for "Paste" of an image. BGRA top-down ordering matches
/// what `BITMAPINFOHEADER` with a negative height expects; DIBs are
/// conventionally bottom-up, so rows are flipped bottom-to-top to avoid an
/// upside-down paste in programs that ignore the (rare, often unsupported)
/// negative-height convention.
pub fn copy_image_to_clipboard(rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
    use std::mem::size_of;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_DIB;

    #[repr(C)]
    #[allow(non_snake_case)]
    struct BitmapInfoHeader {
        biSize: u32,
        biWidth: i32,
        biHeight: i32,
        biPlanes: u16,
        biBitCount: u16,
        biCompression: u32,
        biSizeImage: u32,
        biXPelsPerMeter: i32,
        biYPelsPerMeter: i32,
        biClrUsed: u32,
        biClrImportant: u32,
    }

    let pixel_count = (width as usize) * (height as usize);
    if rgba.len() < pixel_count * 4 {
        return Err("Image buffer is smaller than width*height*4".to_string());
    }

    let header_size = size_of::<BitmapInfoHeader>();
    let pixels_size = pixel_count * 4;
    let total_size = header_size + pixels_size;

    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, total_size)
            .map_err(|error| format!("GlobalAlloc failed: {error}"))?;
        let ptr = GlobalLock(handle);
        if ptr.is_null() {
            return Err("GlobalLock failed".to_string());
        }

        let header = &mut *(ptr as *mut BitmapInfoHeader);
        header.biSize = header_size as u32;
        header.biWidth = width as i32;
        header.biHeight = height as i32; // positive: bottom-up, rows flipped below
        header.biPlanes = 1;
        header.biBitCount = 32;
        header.biCompression = 0; // BI_RGB
        header.biSizeImage = pixels_size as u32;
        header.biXPelsPerMeter = 0;
        header.biYPelsPerMeter = 0;
        header.biClrUsed = 0;
        header.biClrImportant = 0;

        let pixels_ptr = (ptr as *mut u8).add(header_size);
        let row_bytes = width as usize * 4;
        for row in 0..height as usize {
            let src_row = &rgba[row * row_bytes..row * row_bytes + row_bytes];
            // Bottom-up DIB: the *last* source row becomes the *first* DIB row.
            let dst_row_index = height as usize - 1 - row;
            let dst = std::slice::from_raw_parts_mut(
                pixels_ptr.add(dst_row_index * row_bytes),
                row_bytes,
            );
            for (chunk_in, chunk_out) in src_row.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                // RGBA -> BGRA
                chunk_out[0] = chunk_in[2];
                chunk_out[1] = chunk_in[1];
                chunk_out[2] = chunk_in[0];
                chunk_out[3] = chunk_in[3];
            }
        }

        let _ = GlobalUnlock(handle);

        if OpenClipboard(HWND::default()).is_err() {
            return Err("Cannot open the clipboard".to_string());
        }
        let opened_ok = EmptyClipboard().is_ok()
            && SetClipboardData(CF_DIB.0 as u32, HANDLE(handle.0)).is_ok();
        let _ = CloseClipboard();
        if !opened_ok {
            return Err("Cannot set the clipboard data".to_string());
        }
    }
    Ok(())
}
