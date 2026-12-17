//! Discovery of the extensions bundled with the frontend.
//!
//! The legacy SillyTavern frontend asks which extension folders exist under
//! `src/scripts/extensions/*` and then loads each one itself (manifest, script,
//! styles). Third-party extensions are gone with the extension system, so this
//! lists the bundled folders only.

use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use tt_domain::errors::DomainError;

use crate::app::AppState;
use crate::presentation::commands::helpers::log_command;
use crate::presentation::errors::CommandError;

#[derive(Debug, Serialize)]
pub struct BundledExtension {
    pub name: String,
    /// Always `system`: the extension ships with the frontend.
    pub extension_type: &'static str,
}

fn io_error<'a>(root: &'a Path, operation: &'a str) -> impl FnOnce(std::io::Error) -> DomainError + 'a {
    move |error| {
        DomainError::InternalError(format!(
            "Failed to {operation} bundled extensions directory {}: {error}",
            root.display()
        ))
    }
}

pub async fn get_extensions(
    state: Arc<AppState>,
) -> Result<Vec<BundledExtension>, CommandError> {
    log_command("get_extensions");

    let root = state.host.resources.resolve("src/scripts/extensions");
    let mut extensions = Vec::new();
    let mut entries = tokio::fs::read_dir(&root)
        .await
        .map_err(io_error(&root, "read"))?;

    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(io_error(&root, "read"))?
    {
        let path = entry.path();
        if !path.is_dir() || !path.join("manifest.json").is_file() {
            continue;
        }
        let name = entry
            .file_name()
            .to_str()
            .map(str::to_string)
            .ok_or_else(|| {
                DomainError::InternalError(format!(
                    "Extension folder name is not valid UTF-8: {}",
                    path.display()
                ))
            })?;
        extensions.push(BundledExtension {
            name,
            extension_type: "system",
        });
    }

    extensions.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(extensions)
}
