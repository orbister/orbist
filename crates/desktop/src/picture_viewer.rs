use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use gpui::RenderImage;
use image::Frame;

const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_IMAGE_EDGE: u32 = 16_384;
const MAX_CACHE_ENTRIES: usize = 16;

#[derive(Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub render: Arc<RenderImage>,
}

type CacheKey = (PathBuf, Option<SystemTime>, u64);

fn cache() -> &'static Mutex<HashMap<CacheKey, DecodedImage>> {
    orbist_trace::skip!("In-memory decoded image cache keyed by path, mtime, and size");
    static CACHE: OnceLock<Mutex<HashMap<CacheKey, DecodedImage>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Resolves `name` strictly inside `root`, rejecting traversal segments and symlinks
/// whose canonical target leaves `root`.
#[must_use]
pub fn resolve_contained_path(root: &Path, name: &str) -> Option<PathBuf> {
    orbist_trace::skip!("Pure symlink-safe containment check for artifact paths");
    let rel = Path::new(name);
    if name.is_empty()
        || !rel
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let canon_root = fs::canonicalize(root).ok()?;
    let canon_candidate = fs::canonicalize(root.join(rel)).ok()?;
    (canon_candidate.starts_with(&canon_root) && canon_candidate.is_file())
        .then_some(canon_candidate)
}

/// Decodes a real image file on disk into a BGRA `RenderImage` for GPUI, cached by
/// `(path, mtime, length)` so rendering does not re-read or re-decode on every frame.
/// Rejects oversized, missing, unreadable, or corrupt files so the viewer falls back explicitly.
pub fn decode_image_file(path: &Path) -> Result<DecodedImage, String> {
    orbist_trace::skip!("Cached local image decoding for the artifact viewer and comparison pairs");
    let meta = fs::metadata(path).map_err(|error| error.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_owned());
    }
    let len = meta.len();
    if len > MAX_IMAGE_BYTES {
        return Err("image exceeds size limit".to_owned());
    }
    let mtime = meta.modified().ok();
    let key = (path.to_path_buf(), mtime, len);
    if let Ok(guard) = cache().lock()
        && let Some(hit) = guard.get(&key)
    {
        return Ok(hit.clone());
    }
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let image = image::load_from_memory(&bytes).map_err(|error| error.to_string())?;
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 || width > MAX_IMAGE_EDGE || height > MAX_IMAGE_EDGE {
        return Err("image dimensions out of bounds".to_owned());
    }
    let mut bgra = image.into_rgba8();
    // GPUI renders RenderImage frames in BGRA byte order.
    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let decoded = DecodedImage {
        width,
        height,
        render: Arc::new(RenderImage::new(vec![Frame::new(bgra)])),
    };
    if let Ok(mut guard) = cache().lock() {
        if guard.len() >= MAX_CACHE_ENTRIES {
            guard.clear();
        }
        guard.insert(key, decoded.clone());
    }
    Ok(decoded)
}

/// Opens a local artifact file using the platform file opener.
pub fn open_file(path: &Path) -> Result<(), String> {
    orbist_trace::event!("desktop.artifact_open", "exists": path.is_file());
    if !path.is_file() {
        return Err(tr!("This file is not on this computer").to_owned());
    }
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(path);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|error| error.to_string())
}
