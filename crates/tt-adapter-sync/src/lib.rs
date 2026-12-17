// `SyncExecutionFailure` carries a report plus state payloads, which clippy
// counts as a large `Err` variant. The crate is scheduled for removal (sync is
// being dropped), so threading a boxed error through every caller is not
// worth the churn.
#![allow(clippy::result_large_err)]

mod json_file;

pub mod lan_sync;
pub mod sync;
pub mod sync_automation_store;
mod sync_fs;
mod sync_transfer;
pub mod tt_sync;

pub use lan_sync::store::LanSyncStore;
pub use sync::http_client::HttpTtPairingClient;
pub use sync::job_executor::InfrastructureSyncJobExecutor;
pub use sync::lan::client::HttpLanPairingClient;
pub use sync::lan::control::AxumLanServerControl;
pub use sync::lan::discovery::LocalLanAddressDiscovery;
pub use sync::lan::store::LanPeerStore;
pub use sync_automation_store::SyncAutomationStore;
pub use tt_sync::runtime::TtSyncRuntime;
