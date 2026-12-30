//! Pi single-file JS extension application service (`TODO(swarm)` fill-in).

use std::sync::Arc;

use tokio::sync::Mutex;
use tt_ports::pi_extension_store::PiExtensionStore;

#[allow(dead_code)]
pub struct PiExtensionService {
    store: Arc<dyn PiExtensionStore>,
    lock: Mutex<()>,
}

impl PiExtensionService {
    pub fn new(store: Arc<dyn PiExtensionStore>) -> Self {
        Self {
            store,
            lock: Mutex::new(()),
        }
    }
}
