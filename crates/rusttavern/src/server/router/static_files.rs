use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::State;
use axum::http::{Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};

use super::ServerState;
use super::compression::compressed_asset_response;
use super::request_header;

/// Joins a decoded request path onto `root`, rejecting anything that could
/// escape it.
///
/// Only plain components are accepted. `Path::join` replaces the whole base
/// path when the argument is absolute or carries a Windows drive/UNC prefix,
/// so a request for `/%2Fetc%2Fpasswd` or `/C:/Windows/win.ini` would
/// otherwise read an arbitrary file instead of a web-root asset.
pub(super) fn resolve_under_root(root: &Path, relative: &str) -> Option<PathBuf> {
    if relative.is_empty() || relative.contains('\\') {
        return None;
    }

    let mut resolved = root.to_path_buf();
    let mut pushed = false;
    for component in Path::new(relative).components() {
        match component {
            std::path::Component::Normal(segment) => {
                resolved.push(segment);
                pushed = true;
            }
            _ => return None,
        }
    }

    pushed.then_some(resolved)
}

/// True when the last path segment carries a file extension, i.e. the request
/// is for a concrete asset rather than an app deep link.
pub(super) fn looks_like_asset_path(relative: &str) -> bool {
    relative
        .rsplit('/')
        .next()
        .is_some_and(|segment| segment.contains('.'))
}

/// Static file serving with SPA index.html fallback.
pub(super) async fn static_files(
    State(state): State<Arc<ServerState>>,
    request: Request<Body>,
) -> Response {
    let path = request.uri().path();

    let trimmed = path.trim_start_matches('/');
    let relative = if trimmed.is_empty() {
        "index.html".to_string()
    } else {
        percent_decode_path(trimmed)
    };
    serve_static_file(&state.web_root, request, relative).await
}

/// Serves a static file from `root` with SPA index.html fallback.
async fn serve_static_file(root: &Path, request: Request<Body>, relative: String) -> Response {
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }

    let head_only = request.method() == Method::HEAD;
    let if_modified_since = request_header(&request, header::IF_MODIFIED_SINCE);
    let range_header = request_header(&request, header::RANGE);
    let accept_encoding = request_header(&request, header::ACCEPT_ENCODING);

    let Some(file_path) = resolve_under_root(root, &relative) else {
        tracing::debug!("Rejected static path: {relative}");
        return StatusCode::NOT_FOUND.into_response();
    };

    if let Some(metadata) = file_metadata(&file_path).await {
        return serve_file(
            file_path,
            metadata,
            head_only,
            if_modified_since,
            range_header,
            true,
            accept_encoding,
        )
        .await;
    }

    // SPA fallback: unknown deep links serve index.html so the shell loads and
    // the frontend routes internally. A missing *asset* must not: answering a
    // `.js`/`.css`/`.json` request with the HTML shell under status 200 turns a
    // missing file into a MIME-type or JSON parse error far from its cause.
    if looks_like_asset_path(&relative) {
        tracing::debug!("Static asset not found: {relative}");
        return StatusCode::NOT_FOUND.into_response();
    }

    let index_path = root.join("index.html");
    if let Some(metadata) = file_metadata(&index_path).await {
        return serve_file(
            index_path,
            metadata,
            head_only,
            if_modified_since,
            range_header,
            true,
            accept_encoding,
        )
        .await;
    }

    StatusCode::NOT_FOUND.into_response()
}

/// Metadata for `path` when it is a regular file.
///
/// The caller passes the result on to [`serve_file`], so existence and the
/// size/mtime it needs come from one `stat` instead of two per request. With
/// `Cache-Control: no-cache` the browser revalidates every module on reload,
/// which made the duplicate stat a per-asset cost on every page load.
async fn file_metadata(path: &Path) -> Option<std::fs::Metadata> {
    tokio::fs::metadata(path)
        .await
        .ok()
        .filter(|metadata| metadata.is_file())
}

/// Formats a system time as an RFC 7231 HTTP date (second precision).
fn http_date(time: SystemTime) -> String {
    httpdate::fmt_http_date(time)
}

fn parse_http_date(value: &str) -> Option<SystemTime> {
    httpdate::parse_http_date(value).ok()
}

/// Seconds since the UNIX epoch for an HTTP-date comparison (HTTP dates
/// truncate to whole seconds).
fn epoch_secs(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

/// Parses a single `Range: bytes=start-end` request. Supports open-ended
/// (`bytes=start-`), suffix (`bytes=-N`) and closed forms. Returns None for
/// malformed or unsatisfiable ranges (caller responds 416); multi-range
/// requests fall back to the full representation.
pub(super) fn parse_single_range(value: &str, total: u64) -> Option<(u64, u64)> {
    let spec = value.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None; // multi-range: serve the full representation
    }
    let (start, end) = spec.split_once('-')?;
    let start = start.trim();
    let end = end.trim();

    if start.is_empty() {
        // Suffix range: the last N bytes.
        let n: u64 = end.parse().ok()?;
        if n == 0 {
            return None;
        }
        let from = total.saturating_sub(n);
        return Some((from, total.saturating_sub(1)));
    }

    let from: u64 = start.parse().ok()?;
    if from >= total {
        return None;
    }
    let to = if end.is_empty() {
        total - 1
    } else {
        end.parse::<u64>().ok()?.min(total - 1)
    };
    if to < from {
        return None;
    }
    Some((from, to))
}

fn range_not_satisfiable_response(total: u64) -> Response {
    Response::builder()
        .status(StatusCode::RANGE_NOT_SATISFIABLE)
        .header(header::CONTENT_RANGE, format!("bytes */{total}"))
        .header(header::ACCEPT_RANGES, "bytes")
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response())
}

/// Serves a file with Last-Modified conditional requests (304), single-range
/// byte serving (206/416), and chunked streaming. HEAD requests return the
/// metadata without a body.
///
/// `metadata` comes from the caller's existence check ([`file_metadata`]) so the
/// file is stat'd once per request.
///
/// `compress` is set for the static frontend assets `state.web_root` serves (the
/// first page load is ~8MB of JavaScript) and left off for `/__tt/file`, whose
/// user-data bytes must stay exact for `convertFileSrc` consumers.
///
/// Header values arrive pre-extracted as owned strings: `axum::body::Body`
/// wraps an `UnsyncBoxBody`, so borrowing the request across `.await` would
/// make the handler future non-`Send` (the handler trait requires `Send`).
async fn serve_file(
    file_path: PathBuf,
    metadata: std::fs::Metadata,
    head_only: bool,
    if_modified_since: Option<String>,
    range_header: Option<String>,
    compress: bool,
    accept_encoding: Option<String>,
) -> Response {
    let total = metadata.len();
    let last_modified = metadata
        .modified()
        .ok()
        .filter(|time| epoch_secs(*time).is_some())
        .map(http_date);

    // Conditional request: when the client's copy is at least as fresh as the
    // file, answer 304 without reading the file.
    if let Some(modified_since) = if_modified_since
        .as_deref()
        .and_then(parse_http_date)
        && let (Some(modified), Some(since)) = (
            metadata.modified().ok().and_then(epoch_secs),
            epoch_secs(modified_since),
        )
        && modified <= since
    {
        let mut builder = Response::builder().status(StatusCode::NOT_MODIFIED);
        builder = builder.header(header::CACHE_CONTROL, "no-cache");
        if let Some(last_modified) = &last_modified {
            builder = builder.header(header::LAST_MODIFIED, last_modified);
        }
        return builder
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    let file = match tokio::fs::File::open(&file_path).await {
        Ok(file) => file,
        Err(error) => {
            tracing::debug!("Failed to open {}: {}", file_path.display(), error);
            return StatusCode::NOT_FOUND.into_response();
        }
    };

    let content_type = mime_guess::from_path(&file_path)
        .first_or_octet_stream()
        .to_string();

    // Single-range byte serving (206) when a valid Range header is present.
    //
    // An empty file has no satisfiable byte range, so it is handled before the
    // range math: deriving the window from `total - 1` would advertise
    // `Content-Length: 1` for a body that is never sent, and the browser fails
    // the request with a content-length mismatch instead of loading the file.
    let (start, length) = if total == 0 {
        (0u64, 0u64)
    } else if let Some(range_value) = range_header.as_deref().filter(|_| !head_only) {
        match parse_single_range(range_value, total) {
            Some((from, to)) => (from, to - from + 1),
            None => return range_not_satisfiable_response(total),
        }
    } else {
        (0, total)
    };
    let partial = length < total;

    // Whole-file GET only: a ranged response has to stay byte-exact, HEAD returns
    // no body, and the range math above has already had its say (an invalid range
    // must still produce 416 rather than a compressed 200).
    if compress
        && !partial
        && !head_only
        && let Some(response) = compressed_asset_response(
            &file_path,
            &metadata,
            &content_type,
            total,
            accept_encoding.as_deref(),
            last_modified.as_deref(),
        )
        .await
    {
        return response;
    }

    let mut file = file;
    if start > 0 && file.seek(SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    let mut builder = Response::builder();
    builder = builder
        .status(if partial {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, length.to_string());
    if compress {
        // Same URL, two encodings: without this a shared cache can hand the gzipped
        // bytes to a client that never asked for them.
        builder = builder.header(header::VARY, "Accept-Encoding");
    }
    if let Some(last_modified) = &last_modified {
        builder = builder.header(header::LAST_MODIFIED, last_modified);
    }
    if partial {
        let end = start + length - 1;
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total}"),
        );
    }

    if head_only {
        return builder
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    // Stream the requested window in chunks instead of buffering the whole
    // file in memory (a large data file would otherwise double the working
    // set). `take` bounds the stream to the selected range.
    let stream = tokio_util::io::ReaderStream::new(file.take(length));
    builder
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn percent_decode_path(value: &str) -> String {
    percent_encoding::percent_decode_str(value)
        .decode_utf8_lossy()
        .into_owned()
}
