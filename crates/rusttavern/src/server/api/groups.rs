//! `/api/v1/groups` — group chats (several characters in one chat).

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use tt_application::dto::group_dto::{CreateGroupDto, DeleteGroupDto, GroupDto};
use tt_domain::models::group::Group;

use super::regex::body_error;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct GroupCreateRequest {
    pub name: String,
    pub members: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub activation_strategy: Option<i32>,
    #[serde(default)]
    pub allow_self_responses: Option<bool>,
    #[serde(default)]
    pub fav: Option<bool>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct GroupUpdateRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub members: Option<Vec<String>>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub activation_strategy: Option<i32>,
    #[serde(default)]
    pub allow_self_responses: Option<bool>,
    #[serde(default)]
    pub fav: Option<bool>,
}

#[derive(Debug, Serialize, TS)]
pub struct GroupDeleteResponse {
    pub deleted: bool,
}

fn validate_group_name(name: &str) -> Result<String, ApiError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(ApiError::bad_request("Group name is required"));
    }
    Ok(trimmed.to_string())
}

fn create_group_dto(request: &GroupCreateRequest) -> Result<CreateGroupDto, ApiError> {
    let name = validate_group_name(&request.name)?;
    let mut additional = HashMap::new();
    if let Some(description) = &request.description {
        additional.insert("description".to_string(), json!(description));
    }
    Ok(CreateGroupDto {
        name,
        members: request.members.clone(),
        avatar_url: None,
        allow_self_responses: request.allow_self_responses.unwrap_or(false),
        activation_strategy: request.activation_strategy.unwrap_or(0),
        generation_mode: 0,
        disabled_members: Vec::new(),
        chat_metadata: HashMap::new(),
        fav: request.fav.unwrap_or(false),
        chat_id: None,
        chats: None,
        auto_mode_delay: None,
        generation_mode_join_prefix: None,
        generation_mode_join_suffix: None,
        hide_muted_sprites: None,
        additional,
    })
}

fn apply_group_update(group: &mut GroupDto, request: &GroupUpdateRequest) -> Result<(), ApiError> {
    if let Some(name) = &request.name {
        group.name = validate_group_name(name)?;
    }
    if let Some(members) = &request.members {
        group.members = members.clone();
    }
    if let Some(description) = &request.description {
        group
            .additional
            .insert("description".to_string(), Value::String(description.clone()));
    }
    if let Some(strategy) = request.activation_strategy {
        group.activation_strategy = strategy;
    }
    if let Some(allow) = request.allow_self_responses {
        group.allow_self_responses = allow;
    }
    if let Some(fav) = request.fav {
        group.fav = fav;
    }
    Ok(())
}

/// `GET /api/v1/groups`
pub async fn list(State(server): State<Arc<ServerState>>) -> Result<Json<Vec<Group>>, ApiError> {
    log_api("list_groups");
    let state = app_state(&server).await?;
    state
        .services
        .group_service
        .get_all_groups()
        .await
        .map(Json)
        .map_err(|error| ApiError::from(error).with_context("Failed to list groups"))
}

/// `GET /api/v1/groups/{id}`
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Path(id): Path<String>,
) -> Result<Json<Group>, ApiError> {
    log_api("get_group");
    let state = app_state(&server).await?;
    state
        .services
        .group_service
        .get_group(&id)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to get group"))?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("Group {id}")))
}

/// `POST /api/v1/groups`
pub async fn create(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    payload: Result<Json<GroupCreateRequest>, JsonRejection>,
) -> Result<Json<Group>, ApiError> {
    log_api("create_group");
    let Json(request) = payload.map_err(body_error)?;
    let dto = create_group_dto(&request)?;
    let state = app_state(&server).await?;
    let group = state
        .services
        .group_service
        .create_group(dto)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to create group"))?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "group",
        "created",
        Some(group.id.as_str()),
    );
    Ok(Json(group))
}

/// `PUT /api/v1/groups/{id}`
pub async fn update(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
    payload: Result<Json<GroupUpdateRequest>, JsonRejection>,
) -> Result<Json<Group>, ApiError> {
    log_api("update_group");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let existing = state
        .services
        .group_service
        .get_group(&id)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to get group"))?
        .ok_or_else(|| ApiError::not_found(format!("Group {id}")))?;
    let mut dto = GroupDto::from(existing);
    apply_group_update(&mut dto, &request)?;
    let group = state
        .services
        .group_service
        .update_group(dto)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to update group"))?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "group",
        "updated",
        Some(group.id.as_str()),
    );
    Ok(Json(group))
}

/// `DELETE /api/v1/groups/{id}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<GroupDeleteResponse>, ApiError> {
    log_api("delete_group");
    let state = app_state(&server).await?;
    let target = id.clone();
    state
        .services
        .group_service
        .delete_group(DeleteGroupDto { id })
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to delete group"))?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "group",
        "deleted",
        Some(&target),
    );
    Ok(Json(GroupDeleteResponse { deleted: true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request() -> GroupCreateRequest {
        GroupCreateRequest {
            name: "  Party  ".to_string(),
            members: vec!["a.png".to_string(), "b.png".to_string()],
            description: Some("Adventurers".to_string()),
            activation_strategy: Some(2),
            allow_self_responses: Some(true),
            fav: Some(true),
        }
    }

    #[test]
    fn create_trims_the_name_and_keeps_the_description() {
        let dto = create_group_dto(&sample_request()).expect("valid group");
        assert_eq!(dto.name, "Party");
        assert_eq!(dto.members, vec!["a.png", "b.png"]);
        assert_eq!(dto.activation_strategy, 2);
        assert!(dto.allow_self_responses);
        assert!(dto.fav);
        assert_eq!(dto.additional.get("description"), Some(&json!("Adventurers")));
    }

    #[test]
    fn create_rejects_a_blank_name() {
        let mut request = sample_request();
        request.name = "   ".to_string();
        let error = create_group_dto(&request).expect_err("blank name");
        assert_eq!(error.status, axum::http::StatusCode::BAD_REQUEST);
    }

    #[test]
    fn update_merges_only_the_given_fields() {
        let mut group = GroupDto {
            id: "g1".to_string(),
            name: "Old".to_string(),
            members: vec!["a.png".to_string()],
            avatar_url: None,
            allow_self_responses: false,
            activation_strategy: 0,
            generation_mode: 0,
            disabled_members: Vec::new(),
            chat_metadata: HashMap::new(),
            fav: false,
            chat_id: "g1".to_string(),
            chats: vec!["g1".to_string()],
            auto_mode_delay: 5,
            generation_mode_join_prefix: String::new(),
            generation_mode_join_suffix: String::new(),
            hide_muted_sprites: false,
            past_metadata: HashMap::new(),
            date_added: None,
            create_date: None,
            chat_size: None,
            date_last_chat: None,
            additional: HashMap::new(),
        };
        let request = GroupUpdateRequest {
            name: Some("New".to_string()),
            members: Some(vec!["b.png".to_string()]),
            description: Some("Updated".to_string()),
            activation_strategy: Some(1),
            allow_self_responses: None,
            fav: Some(true),
        };
        apply_group_update(&mut group, &request).expect("valid update");
        assert_eq!(group.name, "New");
        assert_eq!(group.members, vec!["b.png"]);
        assert_eq!(group.additional.get("description"), Some(&json!("Updated")));
        assert_eq!(group.activation_strategy, 1);
        assert!(!group.allow_self_responses);
        assert!(group.fav);
        assert_eq!(group.chat_id, "g1", "chat bookkeeping is preserved");
    }
}
