use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;

use http::{Method, StatusCode};
use tt_ports::host_resource::{
    HostResourceSourceRequest, HostResourceStoreError, OpenedHostResource,
    ThumbnailAssetRequest, ThumbnailKind, ThumbnailSelection,
};

use super::*;
use crate::services::host_resource_service::test_support;

#[derive(Default)]
struct Store {
    thumbnail_requests: Mutex<Vec<ThumbnailAssetRequest>>,
}

impl HostResourceAssetStore for Store {
    fn open(
        &self,
        request: HostResourceSourceRequest<'_>,
    ) -> Result<OpenedHostResource, HostResourceStoreError> {
        let (bytes, content_type) = match request {
            HostResourceSourceRequest::UserCss => (b"css".as_slice(), "text/css"),
            HostResourceSourceRequest::UserData { .. } => (b"data".as_slice(), "image/png"),
            HostResourceSourceRequest::Thumbnail(request) => {
                self.thumbnail_requests
                    .lock()
                    .expect("lock")
                    .push(request.clone());
                (b"thumbnail".as_slice(), "image/jpeg")
            }
        };
        Ok(test_support::opened(
            bytes,
            content_type,
            Arc::new(AtomicUsize::new(0)),
        ))
    }
}

#[test]
fn facade_dispatches_known_routes_and_ignores_frontend_assets() {
    let service = HostResourceService::new(false, Arc::new(Store::default()));
    let delivery = HostResourceDeliveryCapabilities::new(true, false);
    let user_css = test_support::request(Method::GET, "/css/user.css");
    let user_data = test_support::request(Method::GET, "/backgrounds/a.png");
    let frontend = test_support::request(Method::GET, "/index.html");

    let user_css_response = service.try_serve(&user_css, delivery).expect("served");
    let user_data_response = service.try_serve(&user_data, delivery).expect("served");

    assert_eq!(user_css_response.body(), b"css");
    assert_eq!(user_data_response.body(), b"data");
    assert!(
        user_css_response.headers()[&RUSTTAVERN_TRACE_ID]
            .to_str()
            .ok()
            .is_some_and(|value| value.starts_with("hr-"))
    );
    assert_ne!(
        user_css_response.headers()[&RUSTTAVERN_TRACE_ID],
        user_data_response.headers()[&RUSTTAVERN_TRACE_ID]
    );
    assert!(service.try_serve(&frontend, delivery).is_none());

    let fallback = service.serve(&frontend, delivery);
    assert_eq!(fallback.status(), StatusCode::NOT_FOUND);
    assert!(fallback.headers().contains_key(&RUSTTAVERN_TRACE_ID));
}

#[test]
fn runtime_thumbnail_setting_updates_subsequent_requests() {
    let store = Arc::new(Store::default());
    let service = HostResourceService::new(false, Arc::clone(&store));
    let avatar = Request::builder()
        .method(Method::GET)
        .uri("/thumbnail?type=avatar&file=a.png")
        .body(Vec::new())
        .expect("request");
    let delivery = HostResourceDeliveryCapabilities::new(true, false);

    service.try_serve(&avatar, delivery).expect("served");
    service.set_avatar_persona_original_images_enabled(true);
    service.try_serve(&avatar, delivery).expect("served");

    assert_eq!(
        store.thumbnail_requests.lock().expect("lock").as_slice(),
        &[
            ThumbnailAssetRequest {
                kind: ThumbnailKind::Avatar,
                file: "a.png".to_string(),
                selection: ThumbnailSelection::PreferGenerated,
            },
            ThumbnailAssetRequest {
                kind: ThumbnailKind::Avatar,
                file: "a.png".to_string(),
                selection: ThumbnailSelection::Original,
            },
        ]
    );
}

#[test]
fn head_never_returns_an_error_body() {
    let service = HostResourceService::new(false, Arc::new(Store::default()));
    let delivery = HostResourceDeliveryCapabilities::new(true, false);
    let invalid_thumbnail = test_support::request(Method::HEAD, "/thumbnail");
    let unknown = test_support::request(Method::HEAD, "/index.html");

    let invalid_thumbnail = service
        .try_serve(&invalid_thumbnail, delivery)
        .expect("handled thumbnail route");
    let unknown = service.serve(&unknown, delivery);

    assert_eq!(invalid_thumbnail.status(), StatusCode::BAD_REQUEST);
    assert!(invalid_thumbnail.body().is_empty());
    assert_eq!(
        invalid_thumbnail.headers()[http::header::CONTENT_LENGTH],
        "22"
    );
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    assert!(unknown.body().is_empty());
    assert_eq!(unknown.headers()[http::header::CONTENT_LENGTH], "9");
}
