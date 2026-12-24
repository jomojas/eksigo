//! The learner's own videos, for the window's <video> element (`video://`). Tauri's asset protocol answers a range
//! with at most 1 MB, and the Mac's web view takes a shorter answer for a broken file: it asks for the index of a
//! long video (2 h 45 min: 1.7 MB) in one piece, and the video then "can't be played". Here a range is sent whole.

use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

use tauri::http::{header, Request, Response, StatusCode};

pub const SCHEME: &str = "video";

/// The most sent at once, so a range asked for can't fill the memory.
const MOST: u64 = 64 << 20;
/// A range without an end gets this much: the web view asks for the rest.
const OPEN_ENDED: u64 = 1 << 20;

/// The files the window may read, each one allowed as it's opened (`video_open`).
static ALLOWED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

pub fn allow(path: &Path) {
    ALLOWED.lock().unwrap().insert(path.to_path_buf());
}

/// The bytes asked for, `start..=end`, or None when the range can't be met. No range is the start of the file.
fn range(asked: Option<&str>, len: u64) -> Option<(u64, u64)> {
    if len == 0 {
        return None;
    }
    let Some(asked) = asked else { return Some((0, (OPEN_ENDED.min(len)) - 1)) };
    // Only the first range: web views ask for one at a time.
    let first = asked.trim().strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = first.split_once('-')?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", n) => {
            let n: u64 = n.parse().ok()?;
            (len.checked_sub(n.min(len))?, len - 1)
        }
        (a, "") => {
            let a: u64 = a.parse().ok()?;
            (a, a.saturating_add(OPEN_ENDED - 1).min(len - 1))
        }
        (a, b) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(len - 1)),
    };
    (start <= end && start < len).then(|| (start, end.min(start + MOST - 1)))
}

fn mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("mov") => "video/quicktime",
        Some("m4v") => "video/x-m4v",
        _ => "video/mp4",
    }
}

fn empty(status: StatusCode) -> Response<Vec<u8>> {
    Response::builder().status(status).body(Vec::new()).unwrap()
}

/// Answers one request of the window's <video> element. Runs off the main thread: it reads the file.
pub fn respond(request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    // `convertFileSrc` puts the whole path, encoded, after the first slash.
    let raw = request.uri().path();
    let path = PathBuf::from(percent_encoding::percent_decode_str(raw.strip_prefix('/').unwrap_or(raw)).decode_utf8_lossy().into_owned());
    if !ALLOWED.lock().unwrap().contains(&path) {
        return empty(StatusCode::FORBIDDEN);
    }
    let Ok(mut file) = File::open(&path) else { return empty(StatusCode::NOT_FOUND) };
    let Ok(len) = file.metadata().map(|m| m.len()) else { return empty(StatusCode::NOT_FOUND) };
    let asked = request.headers().get(header::RANGE).and_then(|r| r.to_str().ok());
    let Some((start, end)) = range(asked, len) else {
        return Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{len}"))
            .body(Vec::new())
            .unwrap();
    };
    let mut body = Vec::with_capacity((end + 1 - start) as usize);
    if file.seek(SeekFrom::Start(start)).and_then(|_| file.take(end + 1 - start).read_to_end(&mut body)).is_err() {
        return empty(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let whole = asked.is_none() && body.len() as u64 == len;
    let mut r = Response::builder()
        .status(if whole { StatusCode::OK } else { StatusCode::PARTIAL_CONTENT })
        .header(header::CONTENT_TYPE, mime(&path))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, body.len())
        // The thumbnail is drawn from a frame (`crossOrigin`), so its pixels must be readable.
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "content-range");
    if !whole {
        r = r.header(header::CONTENT_RANGE, format!("bytes {start}-{}/{len}", start + body.len() as u64 - 1));
    }
    r.body(body).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let mb = OPEN_ENDED;
        // A range is sent whole, also when it's over 1 MB: the index of a long video.
        assert_eq!(range(Some("bytes=8370-1785481"), 500_000_000), Some((8370, 1785481)));
        assert_eq!(range(Some("bytes=0-1"), 10), Some((0, 1)));
        assert_eq!(range(Some("bytes=5-100"), 10), Some((5, 9)));
        assert_eq!(range(Some("bytes=0-"), 10 * mb), Some((0, mb - 1)));
        assert_eq!(range(Some("bytes=0-"), 10), Some((0, 9)));
        assert_eq!(range(Some("bytes=-4"), 10), Some((6, 9)));
        assert_eq!(range(Some("bytes=-40"), 10), Some((0, 9)));
        assert_eq!(range(Some("bytes=0-1,5-6"), 10), Some((0, 1)));
        assert_eq!(range(Some("bytes=0-999999999"), 1 << 40), Some((0, MOST - 1)));
        assert_eq!(range(None, 10), Some((0, 9)));
        assert_eq!(range(Some("bytes=10-"), 10), None);
        assert_eq!(range(Some("bytes=5-2"), 10), None);
        assert_eq!(range(Some("items=0-1"), 10), None);
        assert_eq!(range(Some("bytes=0-1"), 0), None);
    }

    fn get(path: &Path, range: Option<&str>) -> Response<Vec<u8>> {
        let encoded = percent_encoding::utf8_percent_encode(path.to_str().unwrap(), percent_encoding::NON_ALPHANUMERIC);
        let mut r = Request::builder().uri(format!("video://localhost/{encoded}"));
        if let Some(range) = range {
            r = r.header(header::RANGE, range);
        }
        respond(&r.body(Vec::new()).unwrap())
    }

    #[test]
    fn only_allowed_files() {
        let dir = std::env::temp_dir().join(format!("eksigo-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("talk show.mp4");
        std::fs::write(&file, (0..=255u8).cycle().take(3000).collect::<Vec<_>>()).unwrap();
        assert_eq!(get(&file, Some("bytes=0-1")).status(), StatusCode::FORBIDDEN);
        allow(&file);
        let r = get(&file, Some("bytes=10-2009"));
        assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(r.headers()[header::CONTENT_RANGE], "bytes 10-2009/3000");
        assert_eq!(r.headers()[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(r.body().len(), 2000);
        assert_eq!(r.body()[0], 10);
        assert_eq!(get(&file, None).status(), StatusCode::OK);
        assert_eq!(get(&file, Some("bytes=3000-")).status(), StatusCode::RANGE_NOT_SATISFIABLE);
        // Another file in the same folder stays closed.
        let other = dir.join("other.mp4");
        std::fs::write(&other, b"x").unwrap();
        assert_eq!(get(&other, None).status(), StatusCode::FORBIDDEN);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
