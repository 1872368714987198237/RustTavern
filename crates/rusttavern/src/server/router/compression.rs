use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::http::{HeaderValue, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// API gzip bounds: bodies below min or above max pass through identity.
const API_GZIP_MIN_BYTES: usize = 1024;
const API_GZIP_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Gzips successful `/api/v1` JSON responses when the client accepts gzip and the
/// payload is at least [`API_GZIP_MIN_BYTES`]; streaming, binary, non-2xx and already-encoded pass through.
pub(super) async fn api_gzip_middleware(
    request: Request<Body>,
    next: axum::middleware::Next,
) -> Response {
    let accepts = request
        .headers()
        .get(header::ACCEPT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| accepts_gzip(Some(value)));
    let response = next.run(request).await;
    if !accepts
        || !response.status().is_success()
        || response.headers().contains_key(header::CONTENT_ENCODING)
    {
        return response;
    }
    let is_json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    if !is_json {
        return response;
    }

    let (mut parts, body) = response.into_parts();
    let bytes = match collect_bounded_body(body, API_GZIP_MAX_BYTES).await {
        Ok(bytes) => bytes,
        Err(body) => return Response::from_parts(parts, body),
    };
    if bytes.len() < API_GZIP_MIN_BYTES {
        return Response::from_parts(parts, Body::from(bytes));
    }
    let compressed = match tokio::task::spawn_blocking(move || match gzip(&bytes) {
        Some(compressed) => Ok(compressed),
        None => Err(bytes),
    })
    .await
    {
        Ok(Ok(compressed)) => compressed,
        Ok(Err(bytes)) => return Response::from_parts(parts, Body::from(bytes)),
        Err(error) => {
            tracing::error!("API gzip task failed: {error}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    parts
        .headers
        .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    parts
        .headers
        .append(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Ok(length) = HeaderValue::from_str(&compressed.len().to_string()) {
        parts.headers.insert(header::CONTENT_LENGTH, length);
    }
    Response::from_parts(parts, Body::from(compressed))
}

/// Collects a body up to `limit` bytes, returning the reconstructed [`Body`] unchanged when exceeded or failing mid-stream.
async fn collect_bounded_body(mut body: Body, limit: usize) -> Result<bytes::Bytes, Body> {
    use futures_util::StreamExt as _;
    use http_body_util::BodyExt as _;

    let mut collected = Vec::new();
    loop {
        match body.frame().await {
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    if collected.len().saturating_add(data.len()) > limit {
                        let chunks = [bytes::Bytes::from(collected), data];
                        let head = futures_util::stream::iter(
                            chunks.into_iter().map(Ok::<bytes::Bytes, std::io::Error>),
                        );
                        let tail = body
                            .into_data_stream()
                            .map(|result| result.map_err(std::io::Error::other));
                        return Err(Body::from_stream(head.chain(tail)));
                    }
                    collected.extend_from_slice(&data);
                }
            }
            Some(Err(error)) => {
                let stream = futures_util::stream::once(async move {
                    Err::<bytes::Bytes, _>(std::io::Error::other(error))
                });
                return Err(Body::from_stream(stream));
            }
            None => return Ok(bytes::Bytes::from(collected)),
        }
    }
}

/// Asset gzip bounds: below min or above max the asset is served identity.
const GZIP_MIN_BYTES: u64 = 1024;
const GZIP_MAX_BYTES: u64 = 16 * 1024 * 1024;
// ponytail: the cache is cleared wholesale if it ever exceeds these bounds. The real
// frontend stays far below both; if that ever stops holding, switch to FIFO eviction.
const GZIP_CACHE_MAX_ENTRIES: usize = 4096;
const GZIP_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

struct CompressedAsset {
    size: u64,
    modified_millis: i64,
    bytes: bytes::Bytes,
}

/// Gzipped static assets keyed by path. A given (size, mtime) is immutable, so entries
/// are cached across reloads and replaced whenever the pair changes, which keeps
/// "edit a module, reload" serving fresh bytes.
static COMPRESSED_ASSETS: LazyLock<Mutex<HashMap<PathBuf, CompressedAsset>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Whether the client would accept a gzip-encoded response.
fn accepts_gzip(accept_encoding: Option<&str>) -> bool {
    accept_encoding.is_some_and(|value| {
        value.split(',').any(|coding| {
            let mut parameters = coding.split(';');
            let name = parameters.next().unwrap_or("").trim();
            if !name.eq_ignore_ascii_case("gzip") {
                return false;
            }
            // `gzip;q=0` is an explicit refusal: honouring it as acceptance would
            // send a body the client has said it cannot decode.
            !parameters.any(|parameter| {
                ["q=", "Q="].iter().any(|prefix| {
                    parameter
                        .trim()
                        .strip_prefix(prefix)
                        .is_some_and(|value| value.trim().parse::<f32>() == Ok(0.0))
                })
            })
        })
    })
}

/// Whether this payload is text-like. Compressing an already-compressed image or
/// archive costs CPU for nothing.
fn is_compressible(content_type: &str) -> bool {
    content_type.starts_with("text/")
        || content_type.ends_with("javascript")
        || content_type.ends_with("json")
        || content_type.ends_with("xml")
}

/// A whole static asset answered with `Content-Encoding: gzip`; `None` means serve identity.
pub(super) async fn compressed_asset_response(
    file_path: &Path,
    metadata: &std::fs::Metadata,
    content_type: &str,
    total: u64,
    accept_encoding: Option<&str>,
    last_modified: Option<&str>,
) -> Option<Response> {
    if !accepts_gzip(accept_encoding)
        || !is_compressible(content_type)
        || !(GZIP_MIN_BYTES..=GZIP_MAX_BYTES).contains(&total)
    {
        return None;
    }

    let modified_millis = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);

    let bytes = match cached_compressed(file_path, total, modified_millis) {
        Some(bytes) => bytes,
        None => {
            let raw = tokio::fs::read(file_path).await.ok()?;
            // The file changed between the caller's stat and this read: fall back
            // to the identity path rather than advertise a length we do not have.
            if raw.len() as u64 != total {
                return None;
            }
            let compressed = tokio::task::spawn_blocking(move || gzip(&raw))
                .await
                .ok()
                .flatten()?;
            store_compressed(file_path, total, modified_millis, compressed)
        }
    };

    let mut builder = Response::builder();
    builder = builder
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_ENCODING, "gzip")
        .header(header::VARY, "Accept-Encoding")
        .header(header::CACHE_CONTROL, "no-cache")
        // No `Accept-Ranges`: ranges are always answered from the identity bytes,
        // so advertising them for this encoding would promise offsets into a
        // representation the client is not holding.
        .header(header::CONTENT_LENGTH, bytes.len().to_string());
    if let Some(last_modified) = last_modified {
        builder = builder.header(header::LAST_MODIFIED, last_modified);
    }
    Some(
        builder
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
    )
}

fn cached_compressed(file_path: &Path, size: u64, modified_millis: i64) -> Option<bytes::Bytes> {
    let cache = COMPRESSED_ASSETS.lock().ok()?;
    let entry = cache.get(file_path)?;
    (entry.size == size && entry.modified_millis == modified_millis).then(|| entry.bytes.clone())
}

fn store_compressed(
    file_path: &Path,
    size: u64,
    modified_millis: i64,
    bytes: bytes::Bytes,
) -> bytes::Bytes {
    let Ok(mut cache) = COMPRESSED_ASSETS.lock() else {
        return bytes;
    };
    let cached_bytes: usize = cache.values().map(|entry| entry.bytes.len()).sum();
    if cache.len() >= GZIP_CACHE_MAX_ENTRIES || cached_bytes + bytes.len() > GZIP_CACHE_MAX_BYTES {
        cache.clear();
    }
    cache.insert(
        file_path.to_path_buf(),
        CompressedAsset {
            size,
            modified_millis,
            bytes: bytes.clone(),
        },
    );
    bytes
}

fn gzip(raw: &[u8]) -> Option<bytes::Bytes> {
    use std::io::Write as _;

    // Level 1: on text this still lands around 3x smaller, and static assets are
    // compressed on the request path, on a 2.5GHz CPU.
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(raw).ok()?;
    encoder.finish().ok().map(bytes::Bytes::from)
}
