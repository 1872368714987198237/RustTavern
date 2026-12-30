mod range;

mod response;
mod route_classifier;
mod thumbnail;
mod user_css;
mod user_data;

#[cfg(test)]
mod test_support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use http::header::{HeaderName, HeaderValue};
use http::{Method, Request, Response, StatusCode};
use route_classifier::{HostResourceRoute, classify_host_resource_route};
use tt_ports::host_resource::{HostResourceAssetStore, HostResourceReader};

static NEXT_TRACE_SEQUENCE: AtomicU64 = AtomicU64::new(0);
const RUSTTAVERN_TRACE_ID: HeaderName = HeaderName::from_static("x-rusttavern-trace-id");

/// Payload of a host resource response.
///
/// Small payloads (thumbnails, user CSS, error text, every ranged read) stay
/// buffered. A whole-file payload carries a reader so the HTTP layer streams it:
/// buffering a several-hundred-MB background video or attachment would cost the
/// same in RSS, which is fatal on the 1-2GB devices this server targets.
pub enum HostResourcePayload {
    Bytes(Vec<u8>),
    Reader(HostResourceReader),
}

impl HostResourcePayload {
    pub fn from_reader(reader: HostResourceReader) -> Self {
        Self::Reader(reader)
    }

    /// Drop the body, keeping only the headers (`HEAD` requests).
    pub fn clear(&mut self) {
        *self = Self::Bytes(Vec::new());
    }

    /// The buffered bytes.
    ///
    /// Panics on a streaming payload: only paths that materialise the body should
    /// call this, so reaching it with a reader is a bug rather than a case to
    /// handle — silently yielding nothing would ship an empty response.
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Reader(_) => panic!("host resource payload is streamed, not buffered"),
        }
    }

    /// The buffered bytes, consuming the payload. Panics on a streaming payload,
    /// for the same reason as [`Self::bytes`].
    pub fn into_bytes(self) -> Vec<u8> {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Reader(_) => panic!("host resource payload is streamed, not buffered"),
        }
    }

    /// Whether this payload carries no buffered bytes. A streamed payload is not
    /// empty: its bytes exist, they are simply not held here.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Bytes(bytes) if bytes.is_empty())
    }
}

impl From<Vec<u8>> for HostResourcePayload {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(bytes)
    }
}

impl std::fmt::Debug for HostResourcePayload {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bytes(bytes) => formatter.debug_tuple("Bytes").field(&bytes.len()).finish(),
            Self::Reader(_) => formatter.write_str("Reader(..)"),
        }
    }
}

// Both forms are implemented so `assert_eq!(response.body(), b"...")` (which
// compares `&HostResourcePayload` with `&[u8; N]` and needs the by-value impl
// through the blanket `&A: PartialEq<&B>`) and a direct `payload == b"..."`
// both resolve.
impl<const N: usize> PartialEq<[u8; N]> for HostResourcePayload {
    fn eq(&self, other: &[u8; N]) -> bool {
        matches!(self, Self::Bytes(bytes) if bytes.as_slice() == other.as_slice())
    }
}

impl<const N: usize> PartialEq<&[u8; N]> for HostResourcePayload {
    fn eq(&self, other: &&[u8; N]) -> bool {
        matches!(self, Self::Bytes(bytes) if bytes.as_slice() == other.as_slice())
    }
}

pub type HostResourceResponse = Response<HostResourcePayload>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostResourceDeliveryCapabilities {
    supports_not_modified: bool,
    webview_reapplies_range_semantics: bool,
}

impl HostResourceDeliveryCapabilities {
    pub const fn new(supports_not_modified: bool, webview_reapplies_range_semantics: bool) -> Self {
        Self {
            supports_not_modified,
            webview_reapplies_range_semantics,
        }
    }

    const fn supports_not_modified(self) -> bool {
        self.supports_not_modified
    }

    const fn webview_reapplies_range_semantics(self) -> bool {
        self.webview_reapplies_range_semantics
    }
}

pub struct HostResourceService {
    avatar_persona_original_images_enabled: AtomicBool,
    store: Arc<dyn HostResourceAssetStore>,
}

impl HostResourceService {
    pub fn new<S>(avatar_persona_original_images_enabled: bool, store: Arc<S>) -> Self
    where
        S: HostResourceAssetStore + 'static,
    {
        Self {
            avatar_persona_original_images_enabled: AtomicBool::new(
                avatar_persona_original_images_enabled,
            ),
            store,
        }
    }

    pub fn try_serve(
        &self,
        request: &Request<Vec<u8>>,
        delivery: HostResourceDeliveryCapabilities,
    ) -> Option<HostResourceResponse> {
        let response = match classify_host_resource_route(request)? {
            HostResourceRoute::UserCss => Some(user_css::serve_user_css(
                self.store.as_ref(),
                request,
                delivery,
            )),
            HostResourceRoute::Thumbnail => Some(thumbnail::serve_thumbnail(
                self.store.as_ref(),
                self.avatar_persona_original_images_enabled
                    .load(Ordering::Relaxed),
                request,
                delivery,
            )),
            HostResourceRoute::UserDataAsset => Some(user_data::serve_user_data_asset(
                self.store.as_ref(),
                request,
                delivery,
            )),
        }?;

        Some(finalize_response(request, response))
    }

    pub fn set_avatar_persona_original_images_enabled(&self, enabled: bool) {
        self.avatar_persona_original_images_enabled
            .store(enabled, Ordering::Relaxed);
    }

    pub fn serve(
        &self,
        request: &Request<Vec<u8>>,
        delivery: HostResourceDeliveryCapabilities,
    ) -> HostResourceResponse {
        self.try_serve(request, delivery).unwrap_or_else(|| {
            finalize_response(request, response::error(StatusCode::NOT_FOUND, "Not Found"))
        })
    }
}

fn finalize_response(
    request: &Request<Vec<u8>>,
    mut response: HostResourceResponse,
) -> HostResourceResponse {
    if request.method() == Method::HEAD {
        response.body_mut().clear();
    }
    response.headers_mut().insert(
        RUSTTAVERN_TRACE_ID,
        HeaderValue::from_str(&next_trace_id()).expect("controlled trace id"),
    );
    response
}

fn next_trace_id() -> String {
    let sequence = NEXT_TRACE_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
    format!("hr-{sequence}")
}

#[cfg(test)]
mod tests;
