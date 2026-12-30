//! Error contract of the `/api/v1` façade.
//!
//! Every failure is answered as
//! `{"error": {"code": "<stable code>", "message": "<text>"}}` with the
//! matching HTTP status.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use ts_rs::TS;
use tt_application::errors::ApplicationError;
use tt_domain::errors::DomainError;

/// A failure that is ready to be put on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: StatusCode,
    /// Stable machine-readable code; the client branches on this, not on text.
    pub code: &'static str,
    pub message: String,
}

#[derive(Serialize, TS)]
#[ts(rename = "ApiErrorBody")]
pub(super) struct ErrorBody<'a> {
    error: ErrorObject<'a>,
}

#[derive(Serialize, TS)]
#[ts(rename = "ApiErrorObject")]
pub(super) struct ErrorObject<'a> {
    code: &'a str,
    message: &'a str,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    /// The backend is still starting, failed to start, or is shutting down.
    pub fn backend_unavailable(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "backend_unavailable",
            message,
        )
    }

    /// Prefixes the message with what was being attempted, so a bare
    /// "character not found" still says which operation failed.
    pub fn with_context(self, context: &str) -> Self {
        Self {
            message: format!("{context}: {}", self.message),
            ..self
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status;
        if status.is_server_error() {
            tracing::error!(
                target: crate::observability_targets::USER_VISIBLE_ERROR,
                code = self.code,
                "API request failed: {}",
                self.message
            );
        }
        let body = ErrorBody {
            error: ErrorObject {
                code: self.code,
                message: &self.message,
            },
        };
        (status, Json(body)).into_response()
    }
}

impl From<ApplicationError> for ApiError {
    fn from(error: ApplicationError) -> Self {
        let (status, code, message) = match error {
            ApplicationError::ValidationError(msg) => (StatusCode::BAD_REQUEST, "bad_request", msg),
            ApplicationError::Conflict(msg) => (StatusCode::CONFLICT, "conflict", msg),
            ApplicationError::NotFound(msg) => (StatusCode::NOT_FOUND, "not_found", msg),
            ApplicationError::Unauthorized(msg) | ApplicationError::PermissionDenied(msg) => {
                (StatusCode::UNAUTHORIZED, "unauthorized", msg)
            }
            ApplicationError::RateLimited(msg) => {
                (StatusCode::TOO_MANY_REQUESTS, "too_many_requests", msg)
            }
            ApplicationError::UpstreamFailure(failure) => (
                StatusCode::BAD_GATEWAY,
                "upstream_failure",
                failure.to_string(),
            ),
            ApplicationError::Cancelled(msg) => (StatusCode::BAD_REQUEST, "cancelled", msg),
            ApplicationError::Transient(msg) | ApplicationError::InternalError(msg) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "internal", msg)
            }
        };
        Self::new(status, code, message)
    }
}

impl From<DomainError> for ApiError {
    fn from(error: DomainError) -> Self {
        let (status, code, message) = match error {
            DomainError::NotFound(msg) => (StatusCode::NOT_FOUND, "not_found", msg),
            DomainError::InvalidData(msg) => (StatusCode::BAD_REQUEST, "bad_request", msg),
            DomainError::Conflict(msg) => (StatusCode::CONFLICT, "conflict", msg),
            DomainError::AuthenticationError(msg) => (StatusCode::UNAUTHORIZED, "unauthorized", msg),
            DomainError::Cancelled(msg) => (StatusCode::BAD_REQUEST, "cancelled", msg),
            DomainError::RateLimited { message } => {
                (StatusCode::TOO_MANY_REQUESTS, "too_many_requests", message)
            }
            DomainError::UpstreamFailure(failure) => (
                StatusCode::BAD_GATEWAY,
                "upstream_failure",
                failure.to_string(),
            ),
            DomainError::WorkspacePathIsDirectory { path } => (
                StatusCode::BAD_REQUEST,
                "bad_request",
                format!("Workspace path is a directory: {path}"),
            ),
            DomainError::WorkspaceWriteConflict { path, kind } => (
                StatusCode::CONFLICT,
                "conflict",
                format!("Workspace write conflict at {path}: {kind}"),
            ),
            DomainError::Transient(msg) | DomainError::InternalError(msg) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "internal", msg)
            }
        };
        Self::new(status, code, message)
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::http::Request;
    use serde_json::json;
    use tower::ServiceExt;
    use tt_domain::errors::GENERATION_CANCELLED_BY_USER_MESSAGE;

    use super::*;

    #[test]
    fn constructor_sets_status_and_code() {
        let error = ApiError::not_found("character Alice");
        assert_eq!(error.status, StatusCode::NOT_FOUND);
        assert_eq!(error.code, "not_found");
        assert_eq!(error.message, "character Alice");

        let error = ApiError::backend_unavailable("starting");
        assert_eq!(error.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(error.code, "backend_unavailable");
    }

    #[test]
    fn context_keeps_status_and_code() {
        let error = ApiError::not_found("Alice").with_context("Failed to get character");
        assert_eq!(error.status, StatusCode::NOT_FOUND);
        assert_eq!(error.code, "not_found");
        assert_eq!(error.message, "Failed to get character: Alice");
    }

    #[test]
    fn application_errors_map_to_their_codes() {
        let cases = [
            (
                ApplicationError::ValidationError("e".into()),
                StatusCode::BAD_REQUEST,
                "bad_request",
            ),
            (
                ApplicationError::Conflict("e".into()),
                StatusCode::CONFLICT,
                "conflict",
            ),
            (
                ApplicationError::NotFound("e".into()),
                StatusCode::NOT_FOUND,
                "not_found",
            ),
            (
                ApplicationError::Unauthorized("e".into()),
                StatusCode::UNAUTHORIZED,
                "unauthorized",
            ),
            (
                ApplicationError::PermissionDenied("e".into()),
                StatusCode::UNAUTHORIZED,
                "unauthorized",
            ),
            (
                ApplicationError::Cancelled("e".into()),
                StatusCode::BAD_REQUEST,
                "cancelled",
            ),
            (
                ApplicationError::RateLimited("e".into()),
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
            ),
            (
                ApplicationError::Transient("e".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
            ),
            (
                ApplicationError::InternalError("e".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
            ),
        ];
        for (error, status, code) in cases {
            let mapped = ApiError::from(error);
            assert_eq!(mapped.status, status, "status for {code}");
            assert_eq!(mapped.code, code);
        }
    }

    #[test]
    fn domain_errors_map_to_their_codes() {
        let mapped = ApiError::from(DomainError::NotFound("e".into()));
        assert_eq!(mapped.status, StatusCode::NOT_FOUND);
        assert_eq!(mapped.code, "not_found");

        let mapped = ApiError::from(DomainError::InvalidData("e".into()));
        assert_eq!(mapped.status, StatusCode::BAD_REQUEST);
        assert_eq!(mapped.code, "bad_request");

        let mapped = ApiError::from(DomainError::Conflict("busy".into()));
        assert_eq!(mapped.status, StatusCode::CONFLICT);
        assert_eq!(mapped.code, "conflict");

        let mapped = ApiError::from(DomainError::generation_cancelled_by_user());
        assert_eq!(mapped.status, StatusCode::BAD_REQUEST);
        assert_eq!(mapped.code, "cancelled");
        assert_eq!(mapped.message, GENERATION_CANCELLED_BY_USER_MESSAGE);

        let mapped = ApiError::from(DomainError::WorkspaceWriteConflict {
            path: "a.json".into(),
            kind: tt_domain::errors::WorkspaceWriteConflictKind::AlreadyExists {
                actual_sha256: "abc".into(),
            },
        });
        assert_eq!(mapped.status, StatusCode::CONFLICT);
        assert_eq!(mapped.code, "conflict");
    }

    #[tokio::test]
    async fn response_is_the_documented_json_shape() {
        let router: axum::Router = axum::Router::new().route(
            "/missing/{name}",
            axum::routing::get(
                |axum::extract::Path(name): axum::extract::Path<String>| async move {
                    Err::<(), _>(ApiError::not_found(format!("character {name}")))
                },
            ),
        );
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/missing/Alice")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            json,
            json!({ "error": { "code": "not_found", "message": "character Alice" } })
        );
    }
}
