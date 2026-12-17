use std::sync::Arc;

use crate::app::AppState;
use crate::presentation::commands::helpers::{
    log_command, map_command_error,
};
use crate::presentation::errors::CommandError;

pub async fn initialize_default_content(
    state: Arc<AppState>,
) -> Result<(), CommandError> {
    log_command("initialize_default_content");

    state
        .services
        .content_service
        .initialize_default_content("default-user")
        .await
        .map_err(map_command_error("Failed to initialize default content"))
}

pub async fn is_default_content_initialized(
    state: Arc<AppState>,
) -> Result<bool, CommandError> {
    log_command("is_default_content_initialized");

    state
        .services
        .content_service
        .is_default_content_initialized("default-user")
        .await
        .map_err(map_command_error(
            "Failed to check default content initialization state",
        ))
}
