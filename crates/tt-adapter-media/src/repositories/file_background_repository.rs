use async_trait::async_trait;
use std::path::{Path, PathBuf};
use tokio::fs;
use tokio::io::AsyncReadExt;

use tt_domain::errors::DomainError;
use tt_domain::models::background::BackgroundListEntry;
use tt_domain::models::filename::sanitize_filename;
use tt_ports::repositories::background_repository::BackgroundRepository;

/// File system implementation of the BackgroundRepository
pub struct FileBackgroundRepository {
    backgrounds_dir: PathBuf,
}

impl FileBackgroundRepository {
    /// Create a new FileBackgroundRepository instance
    pub fn new(backgrounds_dir: PathBuf) -> Self {
        Self { backgrounds_dir }
    }

    fn normalize_filename(&self, filename: &str) -> Result<String, DomainError> {
        let sanitized = sanitize_filename(filename);
        if sanitized.is_empty() {
            return Err(DomainError::InvalidData(
                "Invalid background filename".to_string(),
            ));
        }

        Ok(sanitized)
    }

    async fn ensure_backgrounds_dir_exists(&self) -> Result<(), DomainError> {
        if fs::try_exists(&self.backgrounds_dir)
            .await
            .map_err(|error| {
                DomainError::InternalError(format!(
                    "Failed to check backgrounds directory '{}': {}",
                    self.backgrounds_dir.display(),
                    error
                ))
            })?
        {
            return Ok(());
        }

        fs::create_dir_all(&self.backgrounds_dir)
            .await
            .map_err(|error| {
                tracing::error!("Failed to create backgrounds directory: {}", error);
                DomainError::InternalError(format!(
                    "Failed to create backgrounds directory: {}",
                    error
                ))
            })
    }
}

#[async_trait]
impl FileBackgroundRepository {
    /// Every image file directly inside the backgrounds directory.
    ///
    /// The frontend asks for this on every settings panel open, so the work is
    /// one directory read plus a bounded header read per file for the
    /// animation check; nothing is hashed or cached.
    pub async fn list_entries(&self) -> Result<Vec<BackgroundListEntry>, DomainError> {
        let mut entries = Vec::new();
        let read = |error: std::io::Error| {
            DomainError::InternalError(format!(
                "Failed to read backgrounds directory {}: {error}",
                self.backgrounds_dir.display()
            ))
        };
        let mut directory = match fs::read_dir(&self.backgrounds_dir).await {
            Ok(directory) => directory,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(entries),
            Err(error) => return Err(read(error)),
        };
        while let Some(entry) = directory.next_entry().await.map_err(read)? {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(filename) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if !is_background_image(filename) {
                continue;
            }
            let is_animated = read_header(&path, ANIMATION_HEADER_BYTES)
                .await?
                .map_or(false, |header| header_describes_animation(&header));
            entries.push(BackgroundListEntry {
                filename: filename.to_string(),
                is_animated,
            });
        }
        entries.sort_by(|left, right| left.filename.cmp(&right.filename));
        Ok(entries)
    }
}

/// The bytes that decide whether an image animates all sit near the start of
/// the file (PNG `acTL`, WebP `VP8X` flags, GIF `NETSCAPE2.0`).
const ANIMATION_HEADER_BYTES: u64 = 1024 * 1024;

fn is_background_image(filename: &str) -> bool {
    let extension = filename.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase());
    matches!(
        extension.as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "avif" | "bmp")
    )
}

fn header_describes_animation(bytes: &[u8]) -> bool {
    let is_png = bytes.starts_with(&[0x89, b'P', b'N', b'G']);
    let is_gif = bytes.starts_with(b"GIF8");
    let is_webp = bytes.starts_with(b"RIFF") && bytes.get(8..12).is_some_and(|signature| signature == b"WEBP".as_slice());
    if is_png {
        // acTL (animation control) must precede the first IDAT.
        return match bytes.windows(4).position(|window| window == b"acTL".as_slice()) {
            Some(position) => bytes.windows(4).position(|window| window == b"IDAT".as_slice()).map_or(true, |idat| position < idat),
            None => false,
        };
    }
    if is_gif {
        // Animated GIFs carry the Netscape looping extension.
        return bytes.windows(11).any(|window| window == b"NETSCAPE2.0".as_slice());
    }
    if is_webp {
        // VP8X flags: bit 1 is the animation flag.
        return bytes.get(12..16).is_some_and(|signature| signature == b"VP8X".as_slice()) && bytes.get(20).is_some_and(|flags| flags & 0x02 != 0);
    }
    false
}

async fn read_header(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, DomainError> {
    let file = match fs::File::open(path).await {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(DomainError::InternalError(format!(
                "Failed to read background {}: {error}",
                path.display()
            )));
        }
    };
    let mut header = Vec::new();
    file.take(limit).read_to_end(&mut header).await.map_err(|error| {
        DomainError::InternalError(format!(
            "Failed to read background {}: {error}",
            path.display()
        ))
    })?;
    Ok(Some(header))
}

#[async_trait]
impl BackgroundRepository for FileBackgroundRepository {
    async fn get_background_list_entries(
        &self,
    ) -> Result<Vec<BackgroundListEntry>, DomainError> {
        self.list_entries().await
    }

    async fn delete_background(&self, filename: &str) -> Result<(), DomainError> {
        tracing::debug!(
            "FileBackgroundRepository: Deleting background: {}",
            filename
        );

        let normalized = self.normalize_filename(filename)?;
        let file_path = self.backgrounds_dir.join(&normalized);
        if !fs::try_exists(&file_path).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to check background file '{}': {}",
                file_path.display(),
                error
            ))
        })? {
            return Err(DomainError::NotFound(format!(
                "Background not found: {}",
                filename
            )));
        }

        fs::remove_file(&file_path).await.map_err(|error| {
            tracing::error!("Failed to delete background file: {}", error);
            DomainError::InternalError(format!("Failed to delete background file: {}", error))
        })?;

        Ok(())
    }

    async fn rename_background(
        &self,
        old_filename: &str,
        new_filename: &str,
    ) -> Result<(), DomainError> {
        tracing::debug!(
            "FileBackgroundRepository: Renaming background from '{}' to '{}'",
            old_filename,
            new_filename
        );

        let old_normalized = self.normalize_filename(old_filename)?;
        let new_normalized = self.normalize_filename(new_filename)?;
        let old_path = self.backgrounds_dir.join(&old_normalized);
        let new_path = self.backgrounds_dir.join(&new_normalized);

        if !fs::try_exists(&old_path).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to check background file '{}': {}",
                old_path.display(),
                error
            ))
        })? {
            return Err(DomainError::NotFound(format!(
                "Background not found: {}",
                old_filename
            )));
        }
        if fs::try_exists(&new_path).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to check background file '{}': {}",
                new_path.display(),
                error
            ))
        })? {
            return Err(DomainError::InvalidData(format!(
                "Background already exists: {}",
                new_filename
            )));
        }

        fs::rename(&old_path, &new_path).await.map_err(|error| {
            tracing::error!("Failed to rename background file: {}", error);
            DomainError::InternalError(format!("Failed to rename background file: {}", error))
        })?;

        Ok(())
    }

    async fn upload_background(&self, filename: &str, data: &[u8]) -> Result<String, DomainError> {
        tracing::debug!(
            "FileBackgroundRepository: Uploading background: {}",
            filename
        );

        self.ensure_backgrounds_dir_exists().await?;

        let normalized = self.normalize_filename(filename)?;
        let file_path = self.backgrounds_dir.join(&normalized);
        fs::write(&file_path, data).await.map_err(|error| {
            tracing::error!("Failed to write background file: {}", error);
            DomainError::InternalError(format!("Failed to write background file: {}", error))
        })?;

        Ok(normalized)
    }

    async fn upload_background_from_path(
        &self,
        filename: &str,
        source_path: &Path,
    ) -> Result<String, DomainError> {
        tracing::debug!(
            "FileBackgroundRepository: Uploading background from path: {}",
            filename
        );

        self.ensure_backgrounds_dir_exists().await?;

        let normalized = self.normalize_filename(filename)?;
        let file_path = self.backgrounds_dir.join(&normalized);

        fs::copy(source_path, &file_path).await.map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                return DomainError::NotFound(format!(
                    "Source background file not found: {}",
                    source_path.display()
                ));
            }

            tracing::error!("Failed to copy background file: {}", error);
            DomainError::InternalError(format!("Failed to copy background file: {}", error))
        })?;

        Ok(normalized)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use tt_ports::repositories::background_repository::BackgroundRepository;

    use super::FileBackgroundRepository;

    #[test]
    fn normalize_filename_matches_upstream_sanitize_filename() {
        let repository = FileBackgroundRepository::new(PathBuf::from("backgrounds"));
        let normalized = repository
            .normalize_filename("..\\bad:*name?.png")
            .expect("filename should be valid after normalization");

        assert_eq!(normalized, "..badname.png");
    }

    #[test]
    fn normalize_filename_rejects_empty_result() {
        let repository = FileBackgroundRepository::new(PathBuf::from("backgrounds"));
        assert!(repository.normalize_filename(" ... ").is_err());
    }

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(test_name: &str) -> Self {
            let mut path = std::env::temp_dir();
            path.push(format!("rusttavern-{test_name}-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[tokio::test]
    async fn upload_background_from_path_copies_file() {
        let temp = TempDirGuard::new("background-upload-from-path");
        let backgrounds_dir = temp.path.join("backgrounds");
        let source_path = temp.path.join("source.bin");

        tokio::fs::write(&source_path, b"ok")
            .await
            .expect("write source");

        let repository = FileBackgroundRepository::new(backgrounds_dir.clone());
        let uploaded = repository
            .upload_background_from_path("a.bin", &source_path)
            .await
            .expect("upload");

        assert_eq!(uploaded, "a.bin");
        let dest_bytes = tokio::fs::read(backgrounds_dir.join("a.bin"))
            .await
            .expect("read destination");
        assert_eq!(dest_bytes, b"ok");
    }
}
