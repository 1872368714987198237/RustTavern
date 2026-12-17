//! Validation of server-side file paths handed in by the frontend.
//!
//! The frontend never gets to name an arbitrary path: every path it sends
//! (`convertFileSrc`, uploads staged on disk, imports) must resolve inside the
//! data root or the upload staging root, in canonical form.

use std::path::{Path, PathBuf};

use crate::presentation::errors::CommandError;

const UPLOAD_STAGING_ROOT_NAME: &str = "rusttavern-upload-staging";

pub fn upload_staging_root() -> PathBuf {
    std::env::temp_dir().join(UPLOAD_STAGING_ROOT_NAME)
}

/// Canonical forms of the two allowed roots, resolved once.
///
/// `validate_server_path` runs on every `/__tt/file` request (chat payloads,
/// extension assets — dozens to hundreds per page load) and both roots are
/// fixed for the process lifetime, so re-canonicalizing them per call was two
/// avoidable syscalls each time; canonicalize is comparatively expensive on
/// Windows.
async fn allowed_roots(data_root: &Path) -> &'static Vec<PathBuf> {
    static ROOTS: tokio::sync::OnceCell<Vec<PathBuf>> = tokio::sync::OnceCell::const_new();

    ROOTS
        .get_or_init(|| async {
            let mut roots = Vec::with_capacity(2);
            for root in [data_root.to_path_buf(), upload_staging_root()] {
                if let Ok(canonical) = canonicalize_with_missing_tail(&root).await {
                    roots.push(canonical);
                }
            }
            roots
        })
        .await
}

/// Validate that `path` resolves inside the data root or the upload staging
/// root, returning its canonical form. The path may point at a not-yet-existing
/// file (e.g. a mkdir/remove target): the nearest existing ancestor is
/// canonicalized and the remainder is re-appended.
pub async fn validate_server_path(path: &str, data_root: &Path) -> Result<PathBuf, CommandError> {
    let requested = PathBuf::from(path.trim());
    if !requested.is_absolute() {
        return Err(CommandError::BadRequest(
            "Server file path must be absolute".to_string(),
        ));
    }

    let canonical = canonicalize_with_missing_tail(&requested).await?;

    for canonical_root in allowed_roots(data_root).await {
        if canonical.starts_with(canonical_root) {
            return Ok(canonical);
        }
    }

    Err(CommandError::BadRequest(format!(
        "Path is outside the server data directory: {}",
        requested.display()
    )))
}

/// `validate_server_path` against a caller-supplied root set, for
/// low-frequency commands whose allowed roots vary (the roots are
/// canonicalized per call, so the hot `/__tt/file` path stays on
/// `validate_server_path` with its cached roots).
pub async fn validate_server_path_in_roots(
    path: &str,
    roots: &[PathBuf],
) -> Result<PathBuf, CommandError> {
    let requested = PathBuf::from(path.trim());
    if !requested.is_absolute() {
        return Err(CommandError::BadRequest(
            "Server file path must be absolute".to_string(),
        ));
    }

    let canonical = canonicalize_with_missing_tail(&requested).await?;

    for root in roots {
        let Ok(canonical_root) = canonicalize_with_missing_tail(root).await else {
            continue;
        };
        if canonical.starts_with(canonical_root) {
            return Ok(canonical);
        }
    }

    Err(CommandError::BadRequest(format!(
        "Path is outside the server data directory: {}",
        requested.display()
    )))
}

async fn canonicalize_with_missing_tail(path: &Path) -> Result<PathBuf, CommandError> {
    let mut existing = path;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();

    loop {
        match tokio::fs::canonicalize(existing).await {
            Ok(canonical) => {
                let mut result = canonical;
                for component in tail.iter().rev() {
                    result.push(component);
                }
                return Ok(result);
            }
            Err(_) => {
                let Some(name) = existing.file_name() else {
                    return Err(CommandError::BadRequest(format!(
                        "Invalid server file path: {}",
                        path.display()
                    )));
                };
                tail.push(name.to_os_string());
                let Some(parent) = existing.parent() else {
                    return Err(CommandError::BadRequest(format!(
                        "Invalid server file path: {}",
                        path.display()
                    )));
                };
                existing = parent;
            }
        }
    }
}

