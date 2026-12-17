//! Host handles: the subset of host services commands reach through
//! `AppState::host`. Kept out of `AppServices` because these are host-bound
//! infrastructure (events, observability, resources), not application
//! services.

use std::path::PathBuf;
use std::sync::Arc;

use crate::app::backend_errors::BackendErrorHub;
use crate::app::dev_observability::DevObservabilityHub;
use crate::app::BackendReadiness;
use crate::infrastructure::assets::ResourceRoots;
use crate::server::stream::StreamRegistry;
use tt_application::services::bundled_template_service::BundledTemplateService;
use tt_application::services::host_resource_service::HostResourceService;
use tt_application::services::runtime_paths_service::RuntimePathsService;
use tt_application::services::user_media_service::UserMediaService;

/// Host-bound handles shared with presentation commands.
pub struct HostHandles {
    pub backend_errors: Arc<BackendErrorHub>,
    pub backend_readiness: Arc<BackendReadiness>,
    pub observability: Arc<DevObservabilityHub>,
    pub host_resources: Arc<HostResourceService>,
    pub user_media: Arc<UserMediaService>,
    pub runtime_paths: Arc<RuntimePathsService>,
    pub templates: Arc<BundledTemplateService>,
    /// Packaged resources root (`default/` and the frontend `src/`).
    pub resources: Arc<ResourceRoots>,
    pub streams: Arc<StreamRegistry>,
    /// Canonical data root; used to validate server-side file access
    /// (`GET /__tt/file`, uploads staged on disk).
    pub data_root: PathBuf,
}
