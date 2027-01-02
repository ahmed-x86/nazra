//! The pictures next to the current one, in file-name order.

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// File name extensions of the formats Nazra can open, in lower case.
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "apng", "jpg", "jpeg", "jpe", "gif", "webp", "bmp", "tif", "tiff", "tga", "ico",
    "qoi", "svg", "pnm", "pbm", "pgm", "ppm", "pam", "exr", "hdr", "avif", "avifs",
    // Camera RAW formats, decoded through `decode::raw` (src/raw.rs).
    "raw", "arw", "cr2", "cr3", "crw", "nef", "nrw", "orf", "rw2", "pef", "raf", "srw", "dng",
    "3fr", "erf", "mef", "mos", "mrw", "x3f", "kdc", "dcr",
];

fn has_image_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

fn sort(files: &mut [PathBuf]) {
    files.sort_by_cached_key(|file| {
        (
            file.file_name()
                .map(|name| name.to_string_lossy().to_lowercase()),
            file.clone(),
        )
    });
}

/// A cached listing of one folder. It is read again only when the folder's
/// modification time changes, so stepping through a big folder stays cheap
/// while added or removed files are still noticed.
pub struct Folder {
    dir: PathBuf,
    stamp: Option<SystemTime>,
    files: Vec<PathBuf>,
}

impl Folder {
    pub const fn new() -> Self {
        Self {
            dir: PathBuf::new(),
            stamp: None,
            files: Vec::new(),
        }
    }

    /// Force the next lookup to read the folder again.
    pub fn invalidate(&mut self) {
        self.stamp = None;
    }

    fn refresh(&mut self, dir: &Path) {
        let stamp = fs::metadata(dir).and_then(|meta| meta.modified()).ok();
        if self.stamp.is_some() && self.stamp == stamp && self.dir == dir {
            return;
        }
        let mut files: Vec<PathBuf> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let path = entry.path();
                if !has_image_extension(&path) {
                    return None;
                }
                let kind = entry.file_type().ok()?;
                (kind.is_file() || (kind.is_symlink() && path.is_file())).then_some(path)
            })
            .collect();
        sort(&mut files);
        self.dir = dir.to_path_buf();
        self.stamp = stamp;
        self.files = files;
    }

    /// The pictures before and after `current`, wrapping around at the ends.
    /// Both are `None` when `current` is the only picture.
    pub fn neighbors(&mut self, current: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
        let dir = current
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        self.refresh(dir);
        let index = match self.files.iter().position(|file| file == current) {
            Some(index) => index,
            None => {
                // A file opened by name whose extension is not on the list.
                self.files.push(current.to_path_buf());
                sort(&mut self.files);
                self.files.iter().position(|file| file == current).unwrap_or(0)
            }
        };
        let count = self.files.len();
        if count < 2 {
            return (None, None);
        }
        (
            Some(self.files[(index + count - 1) % count].clone()),
            Some(self.files[(index + 1) % count].clone()),
        )
    }
}
