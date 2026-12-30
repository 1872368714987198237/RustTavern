use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};
use tokio::fs::{self as tokio_fs, create_dir_all, read_to_string};
use tt_domain::errors::DomainError;
use uuid::Uuid;

use super::replace::{replace_file_with_fallback, replace_file_with_fallback_sync};

/// Read a JSON file and deserialize it
///
/// This is an async function that reads a JSON file from disk and deserializes it
/// into the specified type. It uses tokio's async file I/O operations for better
/// performance and non-blocking behavior.
pub async fn read_json_file<T: DeserializeOwned>(path: &Path) -> Result<T, DomainError> {
    tracing::debug!("Reading JSON file: {:?}", path);

    // Use tokio's async file operations
    let contents = read_to_string(path).await.map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            DomainError::NotFound(format!("File not found: {}", path.display()))
        } else {
            DomainError::InternalError(format!("Failed to read file: {}", e))
        }
    })?;

    serde_json::from_str(&contents)
        .map_err(|e| DomainError::InvalidData(format!("Invalid JSON: {}", e)))
}

/// Generate a unique temporary file path adjacent to `target_path`.
///
/// The bounded, target-independent file name remains valid even when the target
/// already uses the full file-system component length.
pub fn unique_temp_path(target_path: &Path) -> PathBuf {
    target_path.with_file_name(format!(".tauritavern-{}.tmp", Uuid::new_v4().simple()))
}

/// Synchronous variant of `write_json_file` for startup code paths that run before
/// async application services exist.
pub fn write_json_file_sync<T: Serialize + ?Sized>(
    path: &Path,
    data: &T,
) -> Result<(), DomainError> {
    tracing::debug!("Writing JSON file: {:?}", path);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            tracing::error!("Failed to create parent directory for {:?}: {}", path, e);
            DomainError::InternalError(format!("Failed to create directory: {}", e))
        })?;
    }

    let json = serde_json::to_string_pretty(data).map_err(|e| {
        tracing::error!("Failed to serialize to JSON for file {:?}: {}", path, e);
        DomainError::InvalidData(format!("Failed to serialize to JSON: {}", e))
    })?;

    let temp_path = unique_temp_path(path);
    std::fs::write(&temp_path, json.as_bytes()).map_err(|e| {
        tracing::error!(
            "Failed to write JSON temp file {:?} -> {:?}: {}",
            temp_path,
            path,
            e
        );
        DomainError::InternalError(format!("Failed to write file: {}", e))
    })?;
    replace_file_with_fallback_sync(&temp_path, path)?;

    Ok(())
}

/// Write a JSON file
///
/// This is an async function that serializes data to JSON and writes it to a file.
/// It uses tokio's async file I/O operations for better performance and non-blocking behavior.
pub async fn write_json_file<T: Serialize + ?Sized>(
    path: &Path,
    data: &T,
) -> Result<(), DomainError> {
    tracing::debug!("Writing JSON file: {:?}", path);

    // Ensure the parent directory exists
    if let Some(parent) = path.parent() {
        create_dir_all(parent).await.map_err(|e| {
            tracing::error!("Failed to create parent directory for {:?}: {}", path, e);
            DomainError::InternalError(format!("Failed to create directory: {}", e))
        })?;
    }

    // Serialize data to JSON
    let json = serde_json::to_string_pretty(data).map_err(|e| {
        tracing::error!("Failed to serialize to JSON for file {:?}: {}", path, e);
        DomainError::InvalidData(format!("Failed to serialize to JSON: {}", e))
    })?;

    // Write to a unique temp file adjacent to the target, then replace the target.
    //
    // This avoids truncating the target file if the process is interrupted mid-write.
    let temp_path = unique_temp_path(path);
    tokio_fs::write(&temp_path, json.as_bytes())
        .await
        .map_err(|e| {
            tracing::error!(
                "Failed to write JSON temp file {:?} -> {:?}: {}",
                temp_path,
                path,
                e
            );
            DomainError::InternalError(format!("Failed to write file: {}", e))
        })?;
    replace_file_with_fallback(&temp_path, path).await?;

    Ok(())
}

/// List files in a directory with a specific extension
///
/// This is an async function that lists all files in a directory with a specific extension.
/// It uses tokio's async file I/O operations for better performance and non-blocking behavior.
pub async fn list_files_with_extension(
    dir: &Path,
    extension: &str,
) -> Result<Vec<PathBuf>, DomainError> {
    tracing::debug!(
        "Listing files with extension '{}' in directory: {:?}",
        extension,
        dir
    );

    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut entries = tokio_fs::read_dir(dir).await.map_err(|e| {
        tracing::error!("Failed to read directory {:?}: {}", dir, e);
        DomainError::InternalError(format!("Failed to read directory: {}", e))
    })?;

    let mut files = Vec::new();

    // Process each entry in the directory
    while let Some(entry) = entries.next_entry().await.map_err(|e| {
        tracing::error!("Failed to read directory entry: {}", e);
        DomainError::InternalError(format!("Failed to read directory entry: {}", e))
    })? {
        let path = entry.path();

        // Check if it's a file with the specified extension
        if path.is_file() && path.extension().is_some_and(|ext| ext == extension) {
            files.push(path);
        }
    }

    Ok(files)
}

/// Delete a file
///
/// This is an async function that deletes a file from the filesystem.
/// It uses tokio's async file I/O operations for better performance and non-blocking behavior.
pub async fn delete_file(path: &Path) -> Result<(), DomainError> {
    tracing::debug!("Deleting file: {:?}", path);

    if !path.exists() {
        return Ok(());
    }

    tokio_fs::remove_file(path).await.map_err(|e| {
        tracing::error!("Failed to delete file {:?}: {}", path, e);
        DomainError::InternalError(format!("Failed to delete file: {}", e))
    })?;

    Ok(())
}
