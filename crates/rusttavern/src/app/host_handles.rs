//! Host handles: the subset of host-bound paths and infrastructure reached
//! through `AppState::host`.

use std::path::PathBuf;

/// Host-bound handles shared with API routes.
pub struct HostHandles {
    /// Canonical data root used by backup and extension endpoints.
    pub data_root: PathBuf,
}
