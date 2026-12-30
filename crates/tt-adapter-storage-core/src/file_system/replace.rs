use std::io;
use std::path::Path;
use tokio::fs::{self as tokio_fs, create_dir_all};
use tokio::io as tokio_io;
use tt_domain::errors::DomainError;

async fn optional_metadata(path: &Path) -> Result<Option<std::fs::Metadata>, DomainError> {
    match tokio_fs::symlink_metadata(path).await {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(DomainError::InternalError(format!(
            "Failed to read file metadata {:?}: {}",
            path, error
        ))),
    }
}

fn optional_metadata_sync(path: &Path) -> Result<Option<std::fs::Metadata>, DomainError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(DomainError::InternalError(format!(
            "Failed to read file metadata {:?}: {}",
            path, error
        ))),
    }
}

pub(super) struct CopyFileNoReplaceError {
    error: std::io::Error,
    pub(super) target_created: bool,
}

pub(super) async fn copy_file_no_replace(
    source_path: &Path,
    target_path: &Path,
) -> Result<(), CopyFileNoReplaceError> {
    let mut source =
        tokio_fs::File::open(source_path)
            .await
            .map_err(|error| CopyFileNoReplaceError {
                error,
                target_created: false,
            })?;
    let mut target = tokio_fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target_path)
        .await
        .map_err(|error| CopyFileNoReplaceError {
            error,
            target_created: false,
        })?;
    tokio_io::copy(&mut source, &mut target)
        .await
        .map_err(|error| CopyFileNoReplaceError {
            error,
            target_created: true,
        })?;
    Ok(())
}

/// Move a file without replacing an existing target.
///
/// The operation uses `rename` first and falls back to copy/remove when the
/// storage backend cannot provide reliable rename semantics, which is common on
/// Android external app storage. Ambiguous post-error states fail fast.
pub async fn move_file_no_replace_with_fallback(
    source_path: &Path,
    target_path: &Path,
) -> Result<(), DomainError> {
    let Some(source_metadata) = optional_metadata(source_path).await? else {
        return Err(DomainError::NotFound(format!(
            "Source file not found: {}",
            source_path.display()
        )));
    };
    if !source_metadata.is_file() {
        return Err(DomainError::InvalidData(format!(
            "Source path is not a file: {}",
            source_path.display()
        )));
    }
    if optional_metadata(target_path).await?.is_some() {
        return Err(DomainError::InvalidData(format!(
            "Target file already exists: {}",
            target_path.display()
        )));
    }

    if let Some(parent) = target_path.parent() {
        create_dir_all(parent).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to create target parent directory {:?}: {}",
                parent, error
            ))
        })?;
    }

    match tokio_fs::rename(source_path, target_path).await {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            let source_after = optional_metadata(source_path).await?;
            let target_after = optional_metadata(target_path).await?;

            match (source_after, target_after) {
                (None, Some(target_metadata)) if target_metadata.is_file() => {
                    tracing::warn!(
                        "Rename reported an error after moving file {:?} -> {:?}: {}",
                        source_path,
                        target_path,
                        rename_error
                    );
                    Ok(())
                }
                (Some(source_metadata), None) if source_metadata.is_file() => {
                    tracing::warn!(
                        "Rename failed while moving file {:?} -> {:?}: {}. Falling back to copy/remove.",
                        source_path,
                        target_path,
                        rename_error
                    );
                    if let Err(copy_error) = copy_file_no_replace(source_path, target_path).await {
                        if !copy_error.target_created {
                            return Err(DomainError::InternalError(format!(
                                "Failed to move file {:?} -> {:?}. Rename error: {}. Copy fallback error: {}",
                                source_path, target_path, rename_error, copy_error.error
                            )));
                        }

                        return Err(match tokio_fs::remove_file(target_path).await {
                            Ok(()) => DomainError::InternalError(format!(
                                "Failed to move file {:?} -> {:?}. Rename error: {}. Copy fallback error: {}",
                                source_path, target_path, rename_error, copy_error.error
                            )),
                            Err(cleanup_error)
                                if cleanup_error.kind() == std::io::ErrorKind::NotFound =>
                            {
                                DomainError::InternalError(format!(
                                    "Failed to move file {:?} -> {:?}. Rename error: {}. Copy fallback error: {}",
                                    source_path, target_path, rename_error, copy_error.error
                                ))
                            }
                            Err(cleanup_error) => DomainError::InternalError(format!(
                                "Failed to move file {:?} -> {:?}. Rename error: {}. Copy fallback error: {}. Failed to remove partial target: {}",
                                source_path,
                                target_path,
                                rename_error,
                                copy_error.error,
                                cleanup_error
                            )),
                        });
                    }

                    match tokio_fs::remove_file(source_path).await {
                        Ok(()) => Ok(()),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                        Err(error) => Err(DomainError::InternalError(format!(
                            "Copied file {:?} -> {:?}, but failed to remove source file: {}",
                            source_path, target_path, error
                        ))),
                    }
                }
                (Some(_), Some(_)) => Err(DomainError::InternalError(format!(
                    "Failed to move file {:?} -> {:?}. Rename error: {}. Source and target both exist after failure.",
                    source_path, target_path, rename_error
                ))),
                (None, None) => Err(DomainError::InternalError(format!(
                    "Failed to move file {:?} -> {:?}. Rename error: {}. Source and target are both missing after failure.",
                    source_path, target_path, rename_error
                ))),
                (Some(_), None) => Err(DomainError::InvalidData(format!(
                    "Source path is not a file after failed move: {}",
                    source_path.display()
                ))),
                (None, Some(_)) => Err(DomainError::InvalidData(format!(
                    "Target path is not a file after failed move: {}",
                    target_path.display()
                ))),
            }
        }
    }
}

/// Open `path` for write access and flush its data to disk. The extra open is
/// needed because callers drop their write handle before publishing.
async fn sync_file_data(path: &Path) -> Result<(), DomainError> {
    let file = tokio_fs::OpenOptions::new()
        .write(true)
        .open(path)
        .await
        .map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to open file for sync {:?}: {}",
                path, error
            ))
        })?;
    file.sync_all().await.map_err(|error| {
        DomainError::InternalError(format!(
            "Failed to sync file {:?}: {}",
            path, error
        ))
    })
}

/// Replace a file using `rename`, with a copy/remove fallback for storage backends
/// where rename is unreliable (notably Android external app storage).
pub async fn replace_file_with_fallback(
    temp_path: &Path,
    target_path: &Path,
) -> Result<(), DomainError> {
    let Some(temp_metadata) = optional_metadata(temp_path).await? else {
        return Err(DomainError::NotFound(format!(
            "Temp file not found: {}",
            temp_path.display()
        )));
    };
    if !temp_metadata.is_file() {
        return Err(DomainError::InvalidData(format!(
            "Temp path is not a file: {}",
            temp_path.display()
        )));
    }

    // Sync the temp file's data before the rename swaps it into place: after
    // the rename the old target is gone, so a crash in between would leave
    // the target holding unflushed content with nothing to recover from.
    sync_file_data(temp_path).await?;

    match tokio_fs::rename(temp_path, target_path).await {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            let temp_after = optional_metadata(temp_path).await?;
            let target_after = optional_metadata(target_path).await?;

            match (temp_after, target_after) {
                (None, Some(target_metadata)) if target_metadata.is_file() => {
                    tracing::warn!(
                        "Rename reported an error after replacing file {:?} -> {:?}: {}",
                        temp_path,
                        target_path,
                        rename_error
                    );
                    Ok(())
                }
                (Some(temp_metadata), target_after) if temp_metadata.is_file() => {
                    if target_after.is_some_and(|metadata| !metadata.is_file()) {
                        return Err(DomainError::InvalidData(format!(
                            "Target path is not a file after failed replace: {}",
                            target_path.display()
                        )));
                    }

                    tracing::warn!(
                        "Rename failed while replacing file {:?} -> {:?}: {}. Falling back to copy/remove.",
                        temp_path,
                        target_path,
                        rename_error
                    );

                    if let Some(parent) = target_path.parent() {
                        create_dir_all(parent).await.map_err(|error| {
                            DomainError::InternalError(format!(
                                "Failed to create target parent directory {:?}: {}",
                                parent, error
                            ))
                        })?;
                    }

                    tokio_fs::copy(temp_path, target_path)
                        .await
                        .map_err(|copy_error| {
                            DomainError::InternalError(format!(
                                "Failed to replace file {:?} -> {:?}. Rename error: {}. Copy fallback error: {}",
                                temp_path, target_path, rename_error, copy_error
                            ))
                        })?;

                    match tokio_fs::remove_file(temp_path).await {
                        Ok(()) => Ok(()),
                        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                        Err(error) => Err(DomainError::InternalError(format!(
                            "Replaced file {:?} -> {:?}, but failed to remove temp file: {}",
                            temp_path, target_path, error
                        ))),
                    }
                }
                (Some(_), _) => Err(DomainError::InvalidData(format!(
                    "Temp path is not a file after failed replace: {}",
                    temp_path.display()
                ))),
                (None, None) => Err(DomainError::InternalError(format!(
                    "Failed to replace file {:?} -> {:?}. Rename error: {}. Temp and target are both missing after failure.",
                    temp_path, target_path, rename_error
                ))),
                (None, Some(_)) => Err(DomainError::InvalidData(format!(
                    "Target path is not a file after failed replace: {}",
                    target_path.display()
                ))),
            }
        }
    }
}

/// Synchronous variant of `replace_file_with_fallback` for startup/runtime code paths
/// that cannot rely on Tokio being available yet.
pub fn replace_file_with_fallback_sync(
    temp_path: &Path,
    target_path: &Path,
) -> Result<(), DomainError> {
    let Some(temp_metadata) = optional_metadata_sync(temp_path)? else {
        return Err(DomainError::NotFound(format!(
            "Temp file not found: {}",
            temp_path.display()
        )));
    };
    if !temp_metadata.is_file() {
        return Err(DomainError::InvalidData(format!(
            "Temp path is not a file: {}",
            temp_path.display()
        )));
    }

    match std::fs::rename(temp_path, target_path) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            let temp_after = optional_metadata_sync(temp_path)?;
            let target_after = optional_metadata_sync(target_path)?;

            match (temp_after, target_after) {
                (None, Some(target_metadata)) if target_metadata.is_file() => {
                    tracing::warn!(
                        "Rename reported an error after replacing file {:?} -> {:?}: {}",
                        temp_path,
                        target_path,
                        rename_error
                    );
                    Ok(())
                }
                (Some(temp_metadata), target_after) if temp_metadata.is_file() => {
                    if target_after.is_some_and(|metadata| !metadata.is_file()) {
                        return Err(DomainError::InvalidData(format!(
                            "Target path is not a file after failed replace: {}",
                            target_path.display()
                        )));
                    }

                    tracing::warn!(
                        "Rename failed while replacing file {:?} -> {:?}: {}. Falling back to copy/remove.",
                        temp_path,
                        target_path,
                        rename_error
                    );

                    if let Some(parent) = target_path.parent() {
                        std::fs::create_dir_all(parent).map_err(|error| {
                            DomainError::InternalError(format!(
                                "Failed to create target parent directory {:?}: {}",
                                parent, error
                            ))
                        })?;
                    }

                    std::fs::copy(temp_path, target_path).map_err(|copy_error| {
                        DomainError::InternalError(format!(
                            "Failed to replace file {:?} -> {:?}. Rename error: {}. Copy fallback error: {}",
                            temp_path, target_path, rename_error, copy_error
                        ))
                    })?;

                    match std::fs::remove_file(temp_path) {
                        Ok(()) => Ok(()),
                        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                        Err(error) => Err(DomainError::InternalError(format!(
                            "Replaced file {:?} -> {:?}, but failed to remove temp file: {}",
                            temp_path, target_path, error
                        ))),
                    }
                }
                (Some(_), _) => Err(DomainError::InvalidData(format!(
                    "Temp path is not a file after failed replace: {}",
                    temp_path.display()
                ))),
                (None, None) => Err(DomainError::InternalError(format!(
                    "Failed to replace file {:?} -> {:?}. Rename error: {}. Temp and target are both missing after failure.",
                    temp_path, target_path, rename_error
                ))),
                (None, Some(_)) => Err(DomainError::InvalidData(format!(
                    "Target path is not a file after failed replace: {}",
                    target_path.display()
                ))),
            }
        }
    }
}
