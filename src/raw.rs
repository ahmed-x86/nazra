//! Opening camera RAW files (.cr2, .nef, .arw, .dng, ...) by way of the
//! full-size JPEG preview every modern camera embeds in the file.
//!
//! A real RAW decode (demosaicing the sensor's Bayer data, white balance,
//! colour management) is a large, slow pipeline of its own, and the exact
//! rendering is something only the camera maker's own software agrees on
//! pixel for pixel anyway. Every RAW file from a DSLR or mirrorless camera
//! already carries a JPEG rendering of the same shot, usually close to the
//! sensor's full resolution, meant for the camera's own LCD and for fast
//! culling tools. Reusing it keeps Nazra light (no demosaic code, no extra
//! colour-science dependencies) and fast, and reuses the very same JPEG
//! decoder already used for ordinary pictures.
//!
//! The preview is found by scanning the file for JPEG start-of-image /
//! end-of-image markers rather than parsing each maker's own TIFF/MakerNote
//! layout, which differs by manufacturer; scanning works the same way for
//! all of them and is what most preview-extraction tools do in practice. Of
//! the (possibly several) embedded JPEGs, the largest by byte size is kept,
//! since cameras also store a small thumbnail for quick indexing alongside
//! the full preview.

use std::{fs, path::Path};

use image::DynamicImage;

use crate::decode::BoxError;

const SOI: [u8; 2] = [0xFF, 0xD8];
const EOI: [u8; 2] = [0xFF, 0xD9];

/// Find every embedded JPEG in `bytes` and return the largest one's range.
fn largest_embedded_jpeg(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    let mut pos = 0;
    while pos + 1 < bytes.len() {
        if bytes[pos..pos + 2] == SOI {
            // Look for the matching end marker after this start.
            if let Some(end) = bytes[pos + 2..]
                .windows(2)
                .position(|window| window == EOI)
            {
                let stop = pos + 2 + end + 2; // include the EOI marker itself
                let size = stop - pos;
                if best.is_none_or(|(s, e)| size > e - s) {
                    best = Some((pos, stop));
                }
                pos = stop;
                continue;
            }
        }
        pos += 1;
    }
    best
}

/// Whether `path`'s extension marks it as a camera RAW file (see
/// `folder::IMAGE_EXTENSIONS`, which this list must stay in step with).
pub fn is_raw(path: &Path) -> bool {
    const RAW_EXTENSIONS: &[&str] = &[
        "raw", "arw", "cr2", "cr3", "crw", "nef", "nrw", "orf", "rw2", "pef", "raf", "srw",
        "dng", "3fr", "erf", "mef", "mos", "mrw", "x3f", "kdc", "dcr",
    ];
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| RAW_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Decode a RAW file's embedded preview as an ordinary picture.
pub fn decode(path: &Path) -> Result<DynamicImage, BoxError> {
    let bytes = fs::read(path)?;
    let (start, stop) = largest_embedded_jpeg(&bytes)
        .ok_or("no embedded preview JPEG found in this RAW file")?;
    let image = image::load_from_memory(&bytes[start..stop])?;
    Ok(image)
}
