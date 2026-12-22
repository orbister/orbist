use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use gpui::RenderImage;
use image::{Frame, ImageReader, Limits};

pub const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_IMAGE_EDGE: u32 = 8_192;
pub const MAX_IMAGE_PIXELS: u64 = 32 * 1024 * 1024;
pub const MAX_DECODE_ALLOC_BYTES: u64 = 128 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenKind {
    OpenFile,
    RevealInFolder,
}

#[derive(Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub render: Arc<RenderImage>,
}

type CacheKey = (PathBuf, Option<SystemTime>, u64);

fn cache() -> &'static Mutex<HashMap<CacheKey, DecodedImage>> {
    static CACHE: OnceLock<Mutex<HashMap<CacheKey, DecodedImage>>> = OnceLock::new();
    orbist_trace::skip!("In-memory decoded image cache keyed by path, mtime, and size");
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn validate_dimensions(width: u32, height: u32) -> Result<(), String> {
    orbist_trace::skip!("Pure dimension guard before allocating decoded image pixels");
    if width == 0 || height == 0 || width > MAX_IMAGE_EDGE || height > MAX_IMAGE_EDGE {
        return Err("image dimensions out of bounds".to_owned());
    }
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err("image pixel count exceeds limit".to_owned());
    }
    Ok(())
}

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
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0).min(1024 * 1024));
    file.take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err("image exceeds size limit".to_owned());
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_EDGE);
    limits.max_image_height = Some(MAX_IMAGE_EDGE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);

    let mut header_reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    header_reader.limits(limits.clone());
    let (width, height) = header_reader
        .into_dimensions()
        .map_err(|error| error.to_string())?;
    validate_dimensions(width, height)?;

    let mut reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    reader.limits(limits);
    let image = reader.decode().map_err(|error| error.to_string())?;
    let mut bgra = image.into_rgba8();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let result = DecodedImage {
        width,
        height,
        render: Arc::new(RenderImage::new(vec![Frame::new(bgra)])),
    };
    if let Ok(mut guard) = cache().lock() {
        if guard.len() >= MAX_CACHE_ENTRIES {
            guard.clear();
        }
        guard.insert(key, result.clone());
    }
    Ok(result)
}

fn header_matches_extension(ext: &str, header: &[u8]) -> bool {
    orbist_trace::skip!("Pure magic-byte check paired with file extension");
    match ext {
        "png" => header.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => header.starts_with(&[0xFF, 0xD8, 0xFF]),
        "gif" => header.starts_with(b"GIF87a") || header.starts_with(b"GIF89a"),
        "webp" => header.len() >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WEBP",
        "pdf" => header.starts_with(b"%PDF-"),
        _ => false,
    }
}

#[must_use]
pub fn classify_open_kind(path: &Path) -> OpenKind {
    orbist_trace::skip!("Pure allowlist check combining file extension, mode, and magic bytes");
    let Ok(meta) = fs::metadata(path) else {
        return OpenKind::RevealInFolder;
    };
    if !meta.is_file() {
        return OpenKind::RevealInFolder;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 != 0 {
            return OpenKind::RevealInFolder;
        }
    }
    let Some(ext) = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
    else {
        return OpenKind::RevealInFolder;
    };
    let Ok(file) = fs::File::open(path) else {
        return OpenKind::RevealInFolder;
    };
    let mut header = [0_u8; 16];
    let Ok(read) = file.take(header.len() as u64).read(&mut header) else {
        return OpenKind::RevealInFolder;
    };
    if header_matches_extension(&ext, &header[..read]) {
        OpenKind::OpenFile
    } else {
        OpenKind::RevealInFolder
    }
}

#[must_use]
pub fn open_command_spec(path: &Path, kind: OpenKind) -> (String, Vec<OsString>) {
    orbist_trace::skip!("Pure command builder separating safe opens from folder reveals");
    match kind {
        OpenKind::OpenFile => {
            #[cfg(target_os = "macos")]
            {
                ("open".to_owned(), vec![path.as_os_str().to_owned()])
            }
            #[cfg(target_os = "windows")]
            {
                ("explorer".to_owned(), vec![path.as_os_str().to_owned()])
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                ("xdg-open".to_owned(), vec![path.as_os_str().to_owned()])
            }
        }
        OpenKind::RevealInFolder => {
            #[cfg(target_os = "macos")]
            {
                (
                    "open".to_owned(),
                    vec![OsString::from("-R"), path.as_os_str().to_owned()],
                )
            }
            #[cfg(target_os = "windows")]
            {
                let mut arg = OsString::from("/select,");
                arg.push(path.as_os_str());
                ("explorer".to_owned(), vec![arg])
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                if let Ok(file_url) = url::Url::from_file_path(path) {
                    let arg = format!("['{}']", file_url.as_str().replace('\'', "%27"));
                    (
                        "gdbus".to_owned(),
                        vec![
                            OsString::from("call"),
                            OsString::from("--session"),
                            OsString::from("--dest"),
                            OsString::from("org.freedesktop.FileManager1"),
                            OsString::from("--object-path"),
                            OsString::from("/org/freedesktop/FileManager1"),
                            OsString::from("--method"),
                            OsString::from("org.freedesktop.FileManager1.ShowItems"),
                            OsString::from(arg),
                            OsString::new(),
                        ],
                    )
                } else {
                    let parent = path.parent().unwrap_or(path);
                    ("xdg-open".to_owned(), vec![parent.as_os_str().to_owned()])
                }
            }
        }
    }
}

pub fn open_file(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        orbist_trace::event!("desktop.artifact_open", "exists": false, "reveal": false);
        return Err(tr!("This file is not on this computer").to_owned());
    }
    let canonical = fs::canonicalize(path).map_err(|error| error.to_string())?;
    let kind = classify_open_kind(&canonical);
    orbist_trace::event!(
        "desktop.artifact_open",
        "exists": true,
        "reveal": kind == OpenKind::RevealInFolder
    );
    let (program, args) = open_command_spec(&canonical, kind);
    let mut cmd = std::process::Command::new(&program);
    cmd.args(&args);
    match cmd.spawn() {
        Ok(_) => Ok(()),
        #[cfg(all(unix, not(target_os = "macos")))]
        Err(_) if kind == OpenKind::RevealInFolder && program == "gdbus" => {
            let parent = canonical.parent().unwrap_or(&canonical);
            std::process::Command::new("xdg-open")
                .arg(parent)
                .spawn()
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
        Err(error) => Err(error.to_string()),
    }
}
