//! Browser-visible resource services for the HTTP server.
//!
//! Host resources and packaged resource roots are constructed from runtime
//! paths and published through the server context.

use std::sync::Arc;

use crate::app::StartupProfile;
use crate::infrastructure::assets::ResourceRoots;
use crate::infrastructure::paths::RuntimePaths;
use crate::server::config::ServerConfig;
use tt_adapter_media::FilesystemHostResourceStore;
use tt_application::services::host_resource_service::HostResourceService;
use tt_domain::errors::DomainError;

/// Resource services owned by the HTTP server host.
pub struct WebResourceServices {
    pub host_resources: Arc<HostResourceService>,
    pub resources: Arc<ResourceRoots>,
}

impl WebResourceServices {
    pub fn install(
        runtime_paths: &RuntimePaths,
        config: &ServerConfig,
        startup_profile: &StartupProfile,
    ) -> Result<Self, DomainError> {
        let resources = Arc::new(ResourceRoots::new(config.resources_root.clone()));

        let host_resource_store = Arc::new(FilesystemHostResourceStore::from_data_root(
            &runtime_paths.data_root,
        ));
        let host_resource_service = Arc::new(HostResourceService::new(
            startup_profile
                .rusttavern_settings
                .avatar_persona_original_images_enabled,
            host_resource_store,
        ));

        Ok(Self {
            host_resources: host_resource_service,
            resources,
        })
    }
}
