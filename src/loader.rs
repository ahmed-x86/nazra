//! Background loading, the RAM cache and the preview cache.
//!
//! The picture on screen is always `current`. Its two neighbours (previous and
//! next) are only prepared as small previews in the background, so stepping to
//! them shows something at once; their full-size pixels are decoded only once
//! the user actually steps onto them. Opening a picture goes in stages:
//!
//! 1. a small preview from the RAM or disk cache, which decodes very quickly,
//! 2. the full picture, which replaces the preview when it is ready.
//!
//! A preview of every large picture is written to the disk cache after its
//! first full decode, so the next time it is opened it appears immediately.
//! Only the picture actually on screen keeps its full-size pixels in RAM; a
//! neighbour holds at most its (much smaller) preview, which keeps the whole
//! cache close to the memory budget instead of multiples of it.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::SystemTime,
};

use slint::Weak;

use crate::{
    decode::{self, Pixels},
    diskcache::DiskCache,
    MainWindow,
};

/// Most memory used by decoded full-size pictures in the RAM cache. Only the
/// picture actually on screen is guaranteed to fit within it (it is always
/// kept); neighbours borrow from what is left over, and a neighbour that
/// would not fit is kept only as its much smaller preview. This, plus the
/// preview cap below, is what keeps total RSS near the target of ~60-70 MB
/// instead of several times a single picture's decoded size.
const RAM_BUDGET: usize = 48 * 1024 * 1024;

type Stamp = (SystemTime, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn byte_size(pixels: &Pixels) -> usize {
    pixels.width() as usize * pixels.height() as usize * 4
}

/// How good a delivered picture is. A better one replaces a worse one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Preview = 1,
    Full = 2,
}

pub enum Payload {
    Raster(Pixels),
    /// SVG data; Slint renders it on the UI thread.
    Svg(Vec<u8>),
}

/// One picture on its way to the window.
pub struct Shot {
    pub quality: Quality,
    /// Pixel size of the full picture, also for a preview.
    pub width: u32,
    pub height: u32,
    pub payload: Payload,
}

#[derive(Default)]
struct Entry {
    stamp: Option<Stamp>,
    width: u32,
    height: u32,
    preview: Option<Pixels>,
    full: Option<Pixels>,
    /// The full picture was not kept (memory budget) or failed to decode, so
    /// it is not decoded again for as long as this is only a neighbour.
    skipped: bool,
}

impl Entry {
    fn full_bytes(&self) -> usize {
        self.full.as_ref().map_or(0, byte_size)
    }

    fn best(&self) -> Option<Shot> {
        let (quality, pixels) = match (&self.full, &self.preview) {
            (Some(full), _) => (Quality::Full, full),
            (None, Some(preview)) => (Quality::Preview, preview),
            (None, None) => return None,
        };
        Some(Shot {
            quality,
            width: self.width,
            height: self.height,
            payload: Payload::Raster(pixels.clone()),
        })
    }
}

#[derive(Default)]
struct State {
    ram: HashMap<PathBuf, Entry>,
    /// The picture on screen and its neighbours; only these stay in RAM.
    keep: Vec<PathBuf>,
    /// The picture the window waits for.
    wanted: Option<PathBuf>,
    queue: VecDeque<PathBuf>,
    running: HashSet<PathBuf>,
}

impl State {
    fn full_bytes_except(&self, path: &Path) -> usize {
        self.ram
            .iter()
            .filter(|(other, _)| other.as_path() != path)
            .map(|(_, entry)| entry.full_bytes())
            .sum()
    }

    /// Drop the full pictures of neighbours until the budget is met.
    fn enforce_budget(&mut self, protected: &Path) {
        while self.ram.values().map(Entry::full_bytes).sum::<usize>() > RAM_BUDGET {
            let victim = self
                .ram
                .iter()
                .find(|(path, entry)| path.as_path() != protected && entry.full.is_some())
                .map(|(path, _)| path.clone());
            let Some(victim) = victim else { break };
            if let Some(entry) = self.ram.get_mut(&victim) {
                entry.full = None;
                entry.skipped = true;
            }
        }
    }
}

pub struct Loader {
    state: Mutex<State>,
    wake: Condvar,
    window: Weak<MainWindow>,
    disk: Option<DiskCache>,
}

impl Loader {
    /// Start the worker threads and trim the disk cache in the background.
    pub fn start(window: Weak<MainWindow>) -> Arc<Self> {
        let loader = Arc::new(Self {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            window,
            disk: DiskCache::open(),
        });
        let workers = thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 3);
        for index in 0..workers {
            let loader = loader.clone();
            let _ = thread::Builder::new()
                .name(format!("nazra-load-{index}"))
                .spawn(move || loader.work());
        }
        let cleaner = loader.clone();
        let _ = thread::Builder::new()
            .name("nazra-prune".into())
            .spawn(move || {
                if let Some(disk) = &cleaner.disk {
                    disk.prune();
                }
            });
        loader
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The window wants `path` now. Returns the best copy that is already in
    /// RAM, if any, and queues the decoding of the full picture at the front.
    pub fn want(&self, path: &Path) -> Option<Shot> {
        let fresh = stamp(path);
        let mut state = self.lock();
        state.wanted = Some(path.to_path_buf());
        if !state.keep.iter().any(|kept| kept == path) {
            state.keep.push(path.to_path_buf());
        }
        // A file that changed on disk must not be shown from the cache.
        if state.ram.get(path).is_some_and(|entry| entry.stamp != fresh) {
            state.ram.remove(path);
        }
        let shot = state.ram.get(path).and_then(Entry::best);
        let complete = state.ram.get(path).is_some_and(|entry| entry.full.is_some());
        if !complete && !state.running.contains(path) {
            state.queue.retain(|queued| queued != path);
            state.queue.push_front(path.to_path_buf());
            self.wake.notify_one();
        }
        shot
    }

    /// Set the pictures to keep ready: the current one and its neighbours
    /// (next first). Everything else leaves the RAM cache.
    pub fn prefetch(&self, current: &Path, neighbors: &[PathBuf]) {
        let mut keep = vec![current.to_path_buf()];
        for neighbor in neighbors {
            if !keep.contains(neighbor) {
                keep.push(neighbor.clone());
            }
        }
        let mut state = self.lock();
        state.ram.retain(|path, _| keep.contains(path));
        state.queue.clear();
        for path in &keep {
            let entry = state.ram.get(path);
            let has_full = entry.is_some_and(|entry| entry.full.is_some());
            let skipped = entry.is_some_and(|entry| entry.skipped);
            let needed = !has_full && (path == current || !skipped);
            if needed && !state.running.contains(path) {
                state.queue.push_back(path.clone());
            }
        }
        state.keep = keep;
        self.wake.notify_all();
    }

    /// Forget a picture that is about to be deleted, in RAM and on disk.
    /// Call it before the file is moved: the cache key needs its metadata.
    pub fn discard(&self, path: &Path) {
        if let (Some(disk), Some(key)) = (&self.disk, DiskCache::key(path)) {
            disk.remove(&key);
        }
        let mut state = self.lock();
        state.ram.remove(path);
        state.keep.retain(|kept| kept != path);
        state.queue.retain(|queued| queued != path);
        if state.wanted.as_deref() == Some(path) {
            state.wanted = None;
        }
        drop(state);
        crate::trim::release_free_memory();
    }

    /// Release everything that is held in RAM.
    pub fn clear(&self) {
        let mut state = self.lock();
        state.ram.clear();
        state.keep.clear();
        state.queue.clear();
        state.wanted = None;
        drop(state);
        crate::trim::release_free_memory();
    }

    fn work(&self) {
        loop {
            let path = {
                let mut state = self.lock();
                loop {
                    match state.queue.pop_front() {
                        Some(path) if state.running.contains(&path) => continue,
                        Some(path) => {
                            state.running.insert(path.clone());
                            break path;
                        }
                        None => {
                            state = self
                                .wake
                                .wait(state)
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                        }
                    }
                }
            };
            self.process(&path);
            self.lock().running.remove(&path);
            // Every decode here allocates tens of megabytes that are freed
            // again a moment later (the source `DynamicImage`, a discarded
            // full-size buffer that did not fit the budget, a neighbour's
            // oversized preview source). glibc does not return that to the
            // OS on its own, so ask for it explicitly once the job is done;
            // this is what keeps RSS close to what is actually kept, rather
            // than the high-water mark of the biggest picture ever opened.
            crate::trim::release_free_memory();
        }
    }

    fn is_kept(&self, path: &Path) -> bool {
        self.lock().keep.iter().any(|kept| kept == path)
    }

    fn is_wanted(&self, path: &Path) -> bool {
        self.lock().wanted.as_deref() == Some(path)
    }

    /// The best copy of `path` currently in RAM (full picture if we have it,
    /// else its preview), for the rare case (the rotate buttons) that needs
    /// the pixels again without the UI keeping its own long-lived copy.
    pub fn cached_pixels(&self, path: &Path) -> Option<Pixels> {
        self.lock().ram.get(path).and_then(|entry| entry.full.clone().or_else(|| entry.preview.clone()))
    }

    fn has_preview(&self, path: &Path) -> bool {
        self.lock()
            .ram
            .get(path)
            .is_some_and(|entry| entry.preview.is_some() || entry.full.is_some())
    }

    fn process(&self, path: &Path) {
        // The user may have moved on while this job waited in the queue.
        if !self.is_kept(path) {
            return;
        }
        if decode::is_svg(path) {
            // Vector files are cheap: only the one on screen is loaded.
            if self.is_wanted(path) {
                let result = fs::read(path)
                    .map(|bytes| Shot {
                        quality: Quality::Full,
                        width: 0,
                        height: 0,
                        payload: Payload::Svg(bytes),
                    })
                    .map_err(|error| error.to_string());
                self.send(path, result);
            }
            return;
        }

        let stamp = stamp(path);
        let key = self.disk.as_ref().and_then(|_| DiskCache::key(path));
        // A neighbour that is not the picture on screen never needs its
        // full-size pixels decoded: a preview is enough until the user
        // actually steps onto it, and skipping the full decode is what keeps
        // a folder full of large pictures from ever holding more than one of
        // them at full size in RAM at a time.
        let wanted = self.is_wanted(path);
        if !wanted {
            if let (Some(disk), Some(key)) = (&self.disk, &key) {
                if let Some(pixels) = disk.load(key) {
                    // Report the real, oriented size (cheap: header only), not
                    // the smaller preview buffer's own size, so the window's
                    // layout and the info panel see the true resolution.
                    let (width, height) = decode::header_dimensions(path)
                        .unwrap_or_else(|_| (pixels.width(), pixels.height()));
                    self.publish(path, stamp, width, height, Quality::Preview, pixels);
                    return;
                }
            }
        }
        let result = decode::decode(path, |width, height| {
            // While the full decode runs, hand over the cached preview.
            if self.has_preview(path) {
                return;
            }
            if let (Some(disk), Some(key)) = (&self.disk, &key) {
                if let Some(pixels) = disk.load(key) {
                    self.publish(path, stamp, width, height, Quality::Preview, pixels);
                }
            }
        });
        match result {
            Ok(image) => {
                let preview = decode::make_preview(&image);
                if wanted {
                    let pixels = decode::to_pixels(&image);
                    self.publish(path, stamp, image.width(), image.height(), Quality::Full, pixels);
                } else {
                    // Not on screen after all (the folder listing ran after
                    // decoding had already started): keep only the preview.
                    let pixels = preview.as_ref().map_or_else(|| decode::to_pixels(&image), decode::to_pixels);
                    let (width, height) = (image.width(), image.height());
                    self.publish(path, stamp, width, height, Quality::Preview, pixels);
                }
                // Write the preview to the disk cache for next time.
                if let (Some(disk), Some(key)) = (&self.disk, &key) {
                    if !disk.contains(key) {
                        if let Some(preview) = &preview {
                            disk.store(key, preview);
                        }
                    }
                }
            }
            Err(error) => self.fail(path, error.to_string()),
        }
    }

    fn publish(
        &self,
        path: &Path,
        stamp: Option<Stamp>,
        width: u32,
        height: u32,
        quality: Quality,
        pixels: Pixels,
    ) {
        let mut state = self.lock();
        if !state.keep.iter().any(|kept| kept == path) {
            return;
        }
        let wanted = state.wanted.as_deref() == Some(path);
        let size = byte_size(&pixels);
        // The picture on screen is always kept; a neighbour only if it fits.
        let store_full = wanted || state.full_bytes_except(path) + size <= RAM_BUDGET;
        let entry = state.ram.entry(path.to_path_buf()).or_default();
        entry.stamp = stamp;
        entry.width = width;
        entry.height = height;
        match quality {
            Quality::Preview => entry.preview = Some(pixels.clone()),
            Quality::Full if store_full => {
                entry.full = Some(pixels.clone());
                entry.skipped = false;
                // The full picture makes its own preview redundant; dropping
                // it avoids paying for both copies of the picture on screen.
                entry.preview = None;
            }
            Quality::Full => entry.skipped = true,
        }
        if quality == Quality::Full && store_full {
            state.enforce_budget(path);
        }
        drop(state);
        if wanted {
            let payload = Payload::Raster(pixels);
            self.send(path, Ok(Shot { quality, width, height, payload }));
        }
    }

    fn fail(&self, path: &Path, error: String) {
        let wanted = {
            let mut state = self.lock();
            if state.keep.iter().any(|kept| kept == path) {
                state.ram.entry(path.to_path_buf()).or_default().skipped = true;
            }
            state.wanted.as_deref() == Some(path)
        };
        if wanted {
            self.send(path, Err(error));
        }
    }

    /// Deliver a result to the UI thread.
    fn send(&self, path: &Path, result: Result<Shot, String>) {
        let path = path.to_path_buf();
        let _ = self.window.upgrade_in_event_loop(move |window| match result {
            Ok(shot) => crate::apply(&window, &path, shot),
            Err(error) => crate::fail(&window, &path, &error),
        });
    }
}
