//! `/api/v1` — the REST façade the new frontend talks to.
//!
//! Each resource module keeps its handlers thin — path and query in, one
//! service call, JSON or [`ApiError`] out — so that prompt assembly,
//! rendering and generation can be added as further resources without
//! touching the transport. The legacy `/__tt/invoke` contract stays as it is
//! for the old frontend.
//!
//! Errors are always `{"error": {"code", "message"}}` (see [`error`]). A
//! backend that is still starting (or failed to start) answers `503
//! backend_unavailable` on every route. State-changing routes and stream
//! subscriptions require the same CSRF header as `/__tt/invoke`
//! (`x-tt-invoke`), enforced in `server::security`.

pub mod assistant;
pub mod backups;
pub mod characters;
pub mod chats;
pub mod cherry_import;
pub mod compare;
pub mod connections;
pub mod error;
pub mod extensions;
pub mod generation;
pub mod groups;
pub mod interactive;
pub mod macros;
pub mod personas;
pub mod presets;
pub mod prompt;
pub mod quick_replies;
pub mod regex;
pub mod render;
pub mod search;
pub mod settings;
pub mod slash;
pub mod stream;
pub mod sync_events;
pub mod variables;
pub mod worldinfo;
pub mod worldinfo_activation;

#[cfg(test)]
mod bindings;

use std::sync::Arc;

use axum::Router;

use crate::app::AppState;
use crate::server::router::ServerState;

pub use error::ApiError;

/// Route table of the façade, without state so `build_router` can merge it.
pub fn routes() -> Router<Arc<ServerState>> {
    Router::new()
        .route(
            "/api/v1/characters",
            axum::routing::get(characters::list),
        )
        .route(
            "/api/v1/characters",
            axum::routing::post(characters::create),
        )
        .route(
            "/api/v1/characters/import",
            axum::routing::post(characters::import),
        )
        .route(
            "/api/v1/characters/{name}",
            axum::routing::get(characters::get),
        )
        .route(
            "/api/v1/characters/{name}",
            axum::routing::put(characters::update),
        )
        .route(
            "/api/v1/characters/{name}",
            axum::routing::delete(characters::delete),
        )
        .route(
            "/api/v1/characters/{name}/chats",
            axum::routing::get(characters::chats),
        )
        .route(
            "/api/v1/characters/{name}/export",
            axum::routing::get(characters::export),
        )
        .route("/api/v1/chats", axum::routing::get(chats::list))
        .route(
            "/api/v1/chats/{character}",
            axum::routing::post(chats::create),
        )
        .route(
            "/api/v1/chats/checkpoint",
            axum::routing::post(chats::checkpoint),
        )
        .route(
            "/api/v1/chats/{character}/{*file_name}",
            axum::routing::get(chats::get),
        )
        .route(
            "/api/v1/chats/{character}/{*file_name}",
            axum::routing::put(chats::save),
        )
        .route(
            "/api/v1/chats/{character}/{*file_name}",
            axum::routing::delete(chats::delete),
        )
        .route("/api/v1/personas", axum::routing::get(personas::list))
        .route("/api/v1/groups", axum::routing::get(groups::list))
        .route("/api/v1/groups", axum::routing::post(groups::create))
        .route("/api/v1/groups/{id}", axum::routing::get(groups::get))
        .route("/api/v1/groups/{id}", axum::routing::put(groups::update))
        .route("/api/v1/groups/{id}", axum::routing::delete(groups::delete))
        .route(
            "/api/v1/quick-replies",
            axum::routing::get(quick_replies::list),
        )
        .route(
            "/api/v1/quick-replies/{name}",
            axum::routing::put(quick_replies::save),
        )
        .route(
            "/api/v1/quick-replies/{name}",
            axum::routing::delete(quick_replies::delete),
        )
        .route(
            "/api/v1/search/chats",
            axum::routing::post(search::search),
        )
        .route("/api/v1/worldinfo", axum::routing::get(worldinfo::list))
        .route(
            "/api/v1/worldinfo/{name}",
            axum::routing::get(worldinfo::get),
        )
        .route(
            "/api/v1/worldinfo/{name}",
            axum::routing::put(worldinfo::put),
        )
        .route(
            "/api/v1/worldinfo/{name}",
            axum::routing::delete(worldinfo::delete),
        )
        .route(
            "/api/v1/presets/{preset_type}",
            axum::routing::get(presets::list),
        )
        .route(
            "/api/v1/presets/{preset_type}/{name}",
            axum::routing::get(presets::get),
        )
        .route(
            "/api/v1/presets/{preset_type}/{name}",
            axum::routing::put(presets::put),
        )
        .route(
            "/api/v1/presets/{preset_type}/{name}",
            axum::routing::delete(presets::delete),
        )
        .route(
            "/api/v1/connections",
            axum::routing::get(connections::list),
        )
        .route(
            "/api/v1/connections/profiles",
            axum::routing::post(connections::create_profile),
        )
        .route(
            "/api/v1/connections/profiles/{id}",
            axum::routing::put(connections::update_profile),
        )
        .route(
            "/api/v1/connections/profiles/{id}",
            axum::routing::delete(connections::delete_profile),
        )
        .route(
            "/api/v1/connections/profiles/{id}/activate",
            axum::routing::post(connections::activate_profile),
        )
        .route(
            "/api/v1/connections/quick-switch",
            axum::routing::post(connections::quick_switch),
        )
        .route(
            "/api/v1/connections/models",
            axum::routing::post(connections::list_models),
        )
        .route("/api/v1/secrets", axum::routing::get(connections::list_secrets))
        .route("/api/v1/secrets", axum::routing::post(connections::create_secret))
        .route(
            "/api/v1/secrets/{key}/{id}",
            axum::routing::delete(connections::delete_secret),
        )
        .route("/api/v1/settings", axum::routing::get(settings::get))
        .route("/api/v1/settings", axum::routing::patch(settings::patch))
        .route(
            "/api/v1/regex/apply",
            axum::routing::post(regex::apply),
        )
        .route("/api/v1/render", axum::routing::post(render::render))
        .route(
            "/api/v1/macros/expand",
            axum::routing::post(macros::expand),
        )
        .route("/api/v1/variables", axum::routing::get(variables::get))
        .route("/api/v1/variables", axum::routing::put(variables::put))
        .route("/api/v1/prompt/assemble", axum::routing::post(prompt::assemble))
        .route(
            "/api/v1/generation/start",
            axum::routing::post(generation::start),
        )
        .route(
            "/api/v1/generation/abort",
            axum::routing::post(generation::abort),
        )
        .route(
            "/api/v1/generation/branch",
            axum::routing::post(generation::branch),
        )
        .route(
            "/api/v1/generation/compare",
            axum::routing::post(compare::compare),
        )
        .route(
            "/api/v1/generation/{id}",
            axum::routing::get(generation::status),
        )
        .route(
            "/api/v1/generation/{id}/tool-result",
            axum::routing::post(generation::tool_result),
        )
        .route(
            "/api/v1/slash/execute",
            axum::routing::post(slash::execute),
        )
        .route(
            "/api/v1/slash/commands",
            axum::routing::get(slash::commands),
        )
        .route(
            "/api/v1/worldinfo/activate",
            axum::routing::post(worldinfo_activation::activate_world_info),
        )
        .route("/api/v1/events", axum::routing::get(stream::events))
        .route(
            "/api/v1/stream/{stream_id}",
            axum::routing::get(stream::stream),
        )
        .route(
            "/api/v1/assistant/ensure",
            axum::routing::post(assistant::ensure),
        )
        .route(
            "/api/v1/assistant/topic",
            axum::routing::patch(assistant::patch_topic),
        )
        .route(
            "/api/v1/extensions",
            axum::routing::get(extensions::list),
        )
        .route(
            "/api/v1/extensions",
            axum::routing::post(extensions::create),
        )
        .route(
            "/api/v1/extensions/{id}",
            axum::routing::get(extensions::get),
        )
        .route(
            "/api/v1/extensions/{id}",
            axum::routing::put(extensions::update),
        )
        .route(
            "/api/v1/extensions/{id}",
            axum::routing::delete(extensions::delete),
        )
        .route(
            "/api/v1/extensions/{id}/toggle",
            axum::routing::patch(extensions::toggle),
        )
        .route(
            "/api/v1/dice/roll",
            axum::routing::post(interactive::dice_roll),
        )
        .route(
            "/api/v1/tools",
            axum::routing::get(interactive::list_tools),
        )
        .route(
            "/api/v1/interactive/cards",
            axum::routing::get(interactive::list_cards),
        )
        .route(
            "/api/v1/interactive/state",
            axum::routing::get(interactive::get_state),
        )
        .route(
            "/api/v1/interactive/state",
            axum::routing::patch(interactive::patch_state),
        )
        .route(
            "/api/v1/interactive/state/rollback",
            axum::routing::post(interactive::rollback_state),
        )
        .route(
            "/api/v1/interactive/events",
            axum::routing::get(interactive::list_events),
        )
        .route(
            "/api/v1/interactive/events",
            axum::routing::post(interactive::record_event),
        )
        .route(
            "/api/v1/interactive/events/consume",
            axum::routing::post(interactive::consume_events),
        )
        .route(
            "/api/v1/interactive/recall",
            axum::routing::post(interactive::recall),
        )
        .route("/api/v1/backups", axum::routing::get(backups::list))
        .route(
            "/api/v1/backups/preview",
            axum::routing::get(backups::preview),
        )
        .route(
            "/api/v1/backups/create",
            axum::routing::post(backups::create),
        )
        .route(
            "/api/v1/backups/restore",
            axum::routing::post(backups::restore),
        )
        .route(
            "/api/v1/backups/{backup_id}",
            axum::routing::delete(backups::delete),
        )
        .route(
            "/api/v1/import/cherry-studio",
            axum::routing::post(cherry_import::import),
        )
        .route("/api/v1/health", axum::routing::get(health))
}

async fn health() -> &'static str {
    "ok"
}

/// Resolves the initialised application state, or fails with
/// `backend_unavailable` while the backend is still starting.
pub(crate) async fn app_state(server: &ServerState) -> Result<Arc<AppState>, ApiError> {
    server.app_state.get().await
}

/// One debug line per request, on the same target as legacy commands.
pub(crate) fn log_api(operation: &str) {
    tracing::debug!(
        target: crate::observability_targets::COMMAND,
        command = operation,
        "API request",
    );
}

#[cfg(test)]
mod tests;
