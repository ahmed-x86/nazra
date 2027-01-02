//! Preview cache on disk: `$XDG_CACHE_HOME/nazra/previews` on Linux (or
//! `~/.cache/nazra/previews`), `%LOCALAPPDATA%\nazra\previews` on Windows. A
//! preview is a downscaled copy of a large picture that decodes much faster
//! than the original. It is keyed by the file's path, modification time and
//! size, so an edited file never shows an outdated preview.

use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use image::DynamicImage;

use crate::decode::{self, Pixels};

/// Bump when the preview format changes, so old files are ignored.
const FORMAT_VERSION: u64 = 1;
/// When the cache grows past this, the least recently used files are removed.
const LIMIT_BYTES: u64 = 256 * 1024 * 1024;

pub struct DiskCache {
    dir: PathBuf,
}

/// The base cache directory: `$XDG_CACHE_HOME` (or `~/.cache`) on Linux,
/// `%LOCALAPPDATA%` on Windows.
#[cfg(target_os = "windows")]
fn cache_base() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
}

#[cfg(not(target_os = "windows"))]
fn cache_base() -> Option<PathBuf> {
    env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
}

impl DiskCache {
    pub fn open() -> Option<Self> {
        let base = cache_base()?;
        let dir = base.join("nazra").join("previews");
        fs::create_dir_all(&dir).ok()?;
        Some(Self { dir })
    }

    /// Cache key of a file, or `None` if it cannot be read.
    pub fn key(path: &Path) -> Option<String> {
        let meta = fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        // FNV-1a: stable across Rust versions, unlike `DefaultHasher`. The
        // path is hashed through its lossy UTF-8 form: cross-platform (no
        // `OsStrExt`, which is Unix-only), and a lossy round-trip here only
        // risks a rebuilt preview for a path with unusual bytes, never a
        // wrong one.
        let path_text = path.to_string_lossy();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let parts: [&[u8]; 5] = [
            &FORMAT_VERSION.to_le_bytes(),
            path_text.as_bytes(),
            &modified.as_secs().to_le_bytes(),
            &modified.subsec_nanos().to_le_bytes(),
            &meta.len().to_le_bytes(),
        ];
        for byte in parts.into_iter().flatten() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        Some(format!("{hash:016x}"))
    }

    fn find(&self, key: &str) -> Option<PathBuf> {
        ["jpg", "png"]
            .iter()
            .map(|ext| self.dir.join(format!("{key}.{ext}")))
            .find(|file| file.is_file())
    }

    pub fn contains(&self, key: &str) -> bool {
        self.find(key).is_some()
    }

    pub fn load(&self, key: &str) -> Option<Pixels> {
        let file = self.find(key)?;
        let pixels = decode::read_plain(&file).ok()?;
        // Mark it as recently used for the cleanup.
        if let Ok(handle) = fs::File::options().write(true).open(&file) {
            let _ = handle.set_modified(SystemTime::now());
        }
        Some(pixels)
    }

    pub fn store(&self, key: &str, preview: &DynamicImage) {
        let Ok((bytes, ext)) = decode::encode_preview(preview) else {
            return;
        };
        // Write to a temporary file first: several windows can share the cache.
        let tmp = self.dir.join(format!("{key}.{}.tmp", std::process::id()));
        let target = self.dir.join(format!("{key}.{ext}"));
        if fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, &target)).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }

    pub fn remove(&self, key: &str) {
        for ext in ["jpg", "png"] {
            let _ = fs::remove_file(self.dir.join(format!("{key}.{ext}")));
        }
    }

    /// Delete the least recently used previews when the cache is too big.
    pub fn prune(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                meta.is_file()
                    .then(|| (meta.modified().unwrap_or(UNIX_EPOCH), meta.len(), entry.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|file| file.1).sum();
        if total <= LIMIT_BYTES {
            return;
        }
        files.sort_by_key(|file| file.0);
        for (_, size, path) in files {
            if total <= LIMIT_BYTES / 4 * 3 {
                break;
            }
            if fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
    }
}
