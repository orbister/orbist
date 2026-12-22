use std::fs;
use std::path::Path;
use std::sync::Arc;

use gpui::RenderImage;
use image::Frame;

const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_IMAGE_EDGE: u32 = 16_384;

#[derive(Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub render: Arc<RenderImage>,
}

/// Decodes a real image file on disk into a BGRA `RenderImage` for GPUI.
/// Rejects oversized, missing, unreadable, or corrupt files so the viewer falls back explicitly.
pub fn decode_image_file(path: &Path) -> Result<DecodedImage, String> {
    orbist_trace::skip!("Local image decoding for the artifact viewer and comparison pairs");
    let meta = fs::metadata(path).map_err(|error| error.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_owned());
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return Err("image exceeds size limit".to_owned());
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
    let render = Arc::new(RenderImage::new(vec![Frame::new(bgra)]));
    Ok(DecodedImage {
        width,
        height,
        render,
    })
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
    cmd.spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}
