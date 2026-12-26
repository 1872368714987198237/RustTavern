//! `/api/v1/personas` — the user's own identities.
//!
//! A persona is an avatar file plus a description kept in the settings
//! document. This endpoint lists the avatars; the description enters prompt
//! assembly, not the list.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Serialize;
use ts_rs::TS;

use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct PersonaSummary {
    /// Avatar file name inside `User Avatars/`.
    pub avatar: String,
    /// Avatar file name without its extension; what the settings call `name1`.
    pub name: String,
}

impl PersonaSummary {
    fn from_avatar(avatar: String) -> Self {
        let name = avatar
            .rsplit_once('.')
            .filter(|(stem, _)| !stem.is_empty())
            .map(|(stem, _)| stem.to_string())
            .unwrap_or_else(|| avatar.clone());
        Self { avatar, name }
    }
}

/// `GET /api/v1/personas`
pub async fn list(
    State(server): State<Arc<ServerState>>,
) -> Result<Json<Vec<PersonaSummary>>, ApiError> {
    log_api("list_personas");
    let state = app_state(&server).await?;
    state
        .services
        .avatar_service
        .get_avatars()
        .await
        .map(|avatars| Json(avatars.into_iter().map(PersonaSummary::from_avatar).collect()))
        .map_err(|error| ApiError::from(error).with_context("Failed to list personas"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_is_the_avatar_file_stem() {
        assert_eq!(
            PersonaSummary::from_avatar("user.png".to_string()),
            PersonaSummary { avatar: "user.png".to_string(), name: "user".to_string() }
        );
        assert_eq!(
            PersonaSummary::from_avatar("a.b.webp".to_string()).name,
            "a.b",
            "only the last extension is dropped"
        );
        assert_eq!(PersonaSummary::from_avatar("noext".to_string()).name, "noext");
        assert_eq!(PersonaSummary::from_avatar(".hidden".to_string()).name, ".hidden");
    }
}
