use std::sync::Arc;

use crate::app::context::AppContext;
use crate::app::host_handles::HostHandles;
use crate::infrastructure::paths::RuntimePaths;
use crate::server::router::AppStateSlot;

pub mod backend_errors;
pub(crate) mod composition;
pub(crate) mod context;
#[cfg(test)]
mod contract_tests;
pub(crate) mod events;
pub(crate) mod host_handles;
mod startup_profile;
mod state;

pub(crate) use startup_profile::StartupProfile;
pub(crate) use state::AppServices;
pub use state::AppState;

pub fn spawn_initialization(
    app_context: Arc<AppContext>,
    host_handles: HostHandles,
    app_state_slot: Arc<AppStateSlot>,
    runtime_paths: RuntimePaths,
    startup_profile: StartupProfile,
) {
    tokio::spawn(async move {
        match AppState::new(
            app_context,
            runtime_paths,
            startup_profile,
            host_handles,
        )
        .await
        {
            Ok(state) => {
                let state = Arc::new(state);
                if let Err(error) = state
                    .services
                    .content_service
                    .initialize_default_content("default-user")
                    .await
                {
                    let message = format!("Failed to initialize default content: {error}");
                    tracing::error!(
                        target: crate::observability_targets::USER_VISIBLE_ERROR,
                        "{message}",
                    );
                    app_state_slot.set(Err(message));
                    return;
                }
                tracing::debug!("Successfully initialized default content");

                app_state_slot.set(Ok(state.clone()));

                state
                    .services
                    .settings_service
                    .schedule_chat_backup_reconciliation();

                let chat_history_coordinator = state.services.chat_history_coordinator.clone();
                let chat_history_cancel = state.lifecycle.chat_history_cancel.clone();
                tokio::spawn(async move {
                    chat_history_coordinator.run(chat_history_cancel).await;
                });

                tracing::debug!("Application is ready");
            }
            Err(error) => {
                let message = format!("Failed to initialize application state: {}", error);
                tracing::error!(
                    target: crate::observability_targets::USER_VISIBLE_ERROR,
                    "{message}",
                );
                app_state_slot.set(Err(message));
            }
        }
    });
}
