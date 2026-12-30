use std::fs;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::persistence::thumbnail_cache::{
    OpenThumbnailSource, ThumbnailConfig, ThumbnailSourceSnapshot, open_thumbnail_or_original_sync,
    thumbnail_cache_identity,
};
use crate::thumbnails::{avatar_thumbnail_config, background_thumbnail_config};
use tt_contracts::client_asset_paths::UserDataAssetKind;
use tt_contracts::range::ByteRange;
use tt_domain::errors::DomainError;
use tt_domain::models::user_directory::UserDirectory;
use tt_ports::host_resource::{
    HostResourceAssetStore, HostResourceBody, HostResourceReader, HostResourceSourceMetadata,
    HostResourceSourceRequest, HostResourceSourceRevision, HostResourceStoreError,
    OpenedHostResource, ThumbnailAssetRequest, ThumbnailKind, ThumbnailSelection,
};

#[derive(Debug, Clone)]
struct HostResourceRoots {
    user_css_file: PathBuf,
    characters_dir: PathBuf,
    avatars_dir: PathBuf,
    backgrounds_dir: PathBuf,
    assets_dir: PathBuf,
    user_images_dir: PathBuf,
    user_files_dir: PathBuf,
    thumbnails_bg_dir: PathBuf,
    thumbnails_avatar_dir: PathBuf,
    thumbnails_persona_dir: PathBuf,
}

impl HostResourceRoots {
    fn from_data_root(data_root: impl AsRef<Path>) -> Self {
        let data_root = data_root.as_ref();
        let user_dirs = UserDirectory::default_user(data_root);

        Self {
            user_css_file: data_root.join("_css").join("user.css"),
            characters_dir: user_dirs.characters,
            avatars_dir: user_dirs.avatars,
            backgrounds_dir: user_dirs.backgrounds,
            assets_dir: user_dirs.assets,
            user_images_dir: user_dirs.user_images,
            user_files_dir: user_dirs.files,
            thumbnails_bg_dir: user_dirs.thumbnails_bg,
            thumbnails_avatar_dir: user_dirs.thumbnails_avatar,
            thumbnails_persona_dir: user_dirs.thumbnails_persona,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FilesystemHostResourceStore {
    roots: HostResourceRoots,
}

struct OpenHostResourceFile {
    path: PathBuf,
    file: fs::File,
    content_type: String,
    content_length: u64,
    last_modified: SystemTime,
}

struct FileHostResourceBody {
    path: PathBuf,
    file: fs::File,
    content_length: u64,
    last_modified: SystemTime,
}

impl FileHostResourceBody {
    fn ensure_source_unchanged(&self) -> Result<(), HostResourceStoreError> {
        let metadata = self
            .file
            .metadata()
            .map_err(|error| io_error(&self.path, error, "stat after read"))?;
        let last_modified = metadata
            .modified()
            .map_err(|error| io_error(&self.path, error, "read modification time after read"))?;
        if metadata.len() != self.content_length || last_modified != self.last_modified {
            return Err(HostResourceStoreError::internal(format!(
                "Host resource changed while being read: {}",
                self.path.display()
            )));
        }
        Ok(())
    }
}

impl HostResourceBody for FileHostResourceBody {
    fn reader(&self) -> Option<HostResourceReader> {
        // Duplicate the handle we already hold rather than reopening the path: it is
        // the one whose metadata the response headers were derived from, and its read
        // cursor is still at 0 because nothing reads through `&self`.
        let file = self.file.try_clone().ok()?;
        Some(Box::new(tokio::fs::File::from_std(file)))
    }

    fn read(
        mut self: Box<Self>,
        range: Option<ByteRange>,
    ) -> Result<Vec<u8>, HostResourceStoreError> {
        let Some(range) = range else {
            // Reserve the known length up front. Growing a default `Vec` for a large background
            // video or user file reallocates and copies repeatedly, so peak RSS lands well above the
            // file size. (Callers that can stream take `reader` instead; this is the fallback for
            // the paths that must materialise the bytes.)
            let capacity = usize::try_from(self.content_length).unwrap_or(0);
            let mut bytes = Vec::with_capacity(capacity);
            (&mut self.file)
                .take(self.content_length.saturating_add(1))
                .read_to_end(&mut bytes)
                .map_err(|error| io_error(&self.path, error, "read"))?;
            self.ensure_source_unchanged()?;
            return Ok(bytes);
        };

        let range_len = usize::try_from(range.byte_len())
            .map_err(|_| HostResourceStoreError::internal("Range is too large to serve"))?;
        self.file
            .seek(std::io::SeekFrom::Start(range.start()))
            .map_err(|error| io_error(&self.path, error, "seek"))?;

        let mut bytes = vec![0u8; range_len];
        self.file
            .read_exact(&mut bytes)
            .map_err(|error| io_error(&self.path, error, "read range"))?;
        self.ensure_source_unchanged()?;
        Ok(bytes)
    }
}

impl OpenHostResourceFile {
    fn into_resource(self, revision_scope: &[u8]) -> OpenedHostResource {
        let metadata = HostResourceSourceMetadata {
            content_type: self.content_type.clone(),
            content_length: self.content_length,
            last_modified: self.last_modified,
            revision: source_revision(
                revision_scope,
                self.content_length,
                self.last_modified,
                &self.content_type,
            ),
        };
        let body = FileHostResourceBody {
            path: self.path,
            file: self.file,
            content_length: self.content_length,
            last_modified: self.last_modified,
        };
        OpenedHostResource::new(metadata, Box::new(body))
    }
}

impl FilesystemHostResourceStore {
    pub fn from_data_root(data_root: impl AsRef<Path>) -> Self {
        Self {
            roots: HostResourceRoots::from_data_root(data_root),
        }
    }

    #[cfg(test)]
    fn new(roots: HostResourceRoots) -> Self {
        Self { roots }
    }

    fn user_data_root(&self, kind: UserDataAssetKind) -> &Path {
        match kind {
            UserDataAssetKind::Character => &self.roots.characters_dir,
            UserDataAssetKind::Persona => &self.roots.avatars_dir,
            UserDataAssetKind::Background => &self.roots.backgrounds_dir,
            UserDataAssetKind::Asset => &self.roots.assets_dir,
            UserDataAssetKind::UserImage => &self.roots.user_images_dir,
            UserDataAssetKind::UserFile => &self.roots.user_files_dir,
        }
    }

    fn thumbnail_paths(&self, request: &ThumbnailAssetRequest) -> (&Path, &Path, ThumbnailConfig) {
        match request.kind {
            ThumbnailKind::Avatar => (
                &self.roots.characters_dir,
                &self.roots.thumbnails_avatar_dir,
                avatar_thumbnail_config(),
            ),
            ThumbnailKind::Persona => (
                &self.roots.avatars_dir,
                &self.roots.thumbnails_persona_dir,
                avatar_thumbnail_config(),
            ),
            ThumbnailKind::Background => (
                &self.roots.backgrounds_dir,
                &self.roots.thumbnails_bg_dir,
                background_thumbnail_config(),
            ),
        }
    }

    fn open_thumbnail_asset(
        &self,
        request: &ThumbnailAssetRequest,
    ) -> Result<OpenedHostResource, HostResourceStoreError> {
        let (original_root, thumbnail_root, config) = self.thumbnail_paths(request);
        maybe_sweep_thumbnail_dir(thumbnail_root);
        let original_path = original_root.join(&request.file);
        let thumbnail_path = thumbnail_root.join(&request.file);
        let original = open_file(&original_path)?;

        if request.selection == ThumbnailSelection::Original {
            return Ok(original.into_resource(thumbnail_original_revision_scope(request.kind)));
        }

        let original_revision = source_revision(
            thumbnail_original_revision_scope(request.kind),
            original.content_length,
            original.last_modified,
            &original.content_type,
        );
        let cache_identity = thumbnail_cache_identity(original_revision.as_bytes(), config);
        let source_snapshot = ThumbnailSourceSnapshot {
            content_length: original.content_length,
            last_modified: original.last_modified,
        };
        let selected = open_thumbnail_or_original_sync(
            original.file,
            &original_path,
            source_snapshot,
            &thumbnail_path,
            config,
            &cache_identity,
            request.selection == ThumbnailSelection::RequireGenerated,
        )
        .map_err(host_resource_error_from_domain)?;

        match selected {
            OpenThumbnailSource::Original(file) => {
                Ok(open_file_handle(&original_path, file, None)?
                    .into_resource(thumbnail_original_revision_scope(request.kind)))
            }
            OpenThumbnailSource::CachedJpeg(file) => {
                Ok(open_file_handle(&thumbnail_path, file, Some("image/jpeg"))?
                    .into_resource(&cache_identity))
            }
        }
    }
}

/// Sweep every N thumbnail opens: keeps each thumbnail directory bounded by
/// deleting the oldest files when the cap is exceeded (thumbnails are
/// regenerable on demand, so age-based eviction is safe).
const THUMBNAIL_SWEEP_EVERY_N_CALLS: u64 = 256;
const THUMBNAIL_DIR_MAX_FILES: usize = 1200;
static THUMBNAIL_SWEEP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn maybe_sweep_thumbnail_dir(root: &Path) {
    let calls = THUMBNAIL_SWEEP_COUNTER.fetch_add(1, Ordering::Relaxed);
    if !calls.is_multiple_of(THUMBNAIL_SWEEP_EVERY_N_CALLS) {
        return;
    }

    let mut files = Vec::new();
    collect_thumbnail_files(root, &mut files);
    if files.len() <= THUMBNAIL_DIR_MAX_FILES {
        return;
    }
    files.sort_by_key(|(_, modified)| *modified);
    let excess = files.len() - THUMBNAIL_DIR_MAX_FILES;
    for (path, _) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

fn collect_thumbnail_files(dir: &Path, out: &mut Vec<(PathBuf, SystemTime)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            collect_thumbnail_files(&path, out);
        } else if meta.is_file() {
            out.push((path, meta.modified().unwrap_or(UNIX_EPOCH)));
        }
    }
}

impl HostResourceAssetStore for FilesystemHostResourceStore {
    fn open(
        &self,
        request: HostResourceSourceRequest<'_>,
    ) -> Result<OpenedHostResource, HostResourceStoreError> {
        match request {
            HostResourceSourceRequest::UserCss => {
                Ok(open_file(&self.roots.user_css_file)?.into_resource(b"user-css"))
            }
            HostResourceSourceRequest::UserData {
                kind,
                relative_path,
            } => Ok(open_file(&self.user_data_root(kind).join(relative_path))?
                .into_resource(user_data_revision_scope(kind))),
            HostResourceSourceRequest::Thumbnail(request) => self.open_thumbnail_asset(request),
        }
    }
}

fn open_file(path: &Path) -> Result<OpenHostResourceFile, HostResourceStoreError> {
    let file = fs::File::open(path).map_err(|error| io_error(path, error, "open"))?;
    open_file_handle(path, file, None)
}

fn open_file_handle(
    path: &Path,
    file: fs::File,
    content_type: Option<&str>,
) -> Result<OpenHostResourceFile, HostResourceStoreError> {
    let metadata = file
        .metadata()
        .map_err(|error| io_error(path, error, "stat"))?;

    if !metadata.is_file() {
        return Err(HostResourceStoreError::not_found(format!(
            "Host resource not found: {}",
            path.display()
        )));
    }

    let last_modified = metadata
        .modified()
        .map_err(|error| io_error(path, error, "read modification time"))?;
    Ok(OpenHostResourceFile {
        path: path.to_path_buf(),
        file,
        content_type: content_type
            .map(str::to_owned)
            .unwrap_or_else(|| mime_type_for_path(path)),
        content_length: metadata.len(),
        last_modified,
    })
}

fn source_revision(
    scope: &[u8],
    content_length: u64,
    last_modified: SystemTime,
    content_type: &str,
) -> HostResourceSourceRevision {
    let mut revision = Vec::with_capacity(scope.len() + content_type.len() + 32);
    revision.extend_from_slice(b"host-source-v1\0");
    revision.extend_from_slice(scope);
    revision.push(0);
    revision.extend_from_slice(&content_length.to_be_bytes());
    match last_modified.duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            revision.push(1);
            revision.extend_from_slice(&duration.as_secs().to_be_bytes());
            revision.extend_from_slice(&duration.subsec_nanos().to_be_bytes());
        }
        Err(error) => {
            let duration = error.duration();
            revision.push(0);
            revision.extend_from_slice(&duration.as_secs().to_be_bytes());
            revision.extend_from_slice(&duration.subsec_nanos().to_be_bytes());
        }
    }
    revision.extend_from_slice(content_type.as_bytes());
    HostResourceSourceRevision::new(revision)
}

fn mime_type_for_path(path: &Path) -> String {
    mime_guess::from_path(path)
        .first_or_octet_stream()
        .essence_str()
        .to_string()
}

fn user_data_revision_scope(kind: UserDataAssetKind) -> &'static [u8] {
    match kind {
        UserDataAssetKind::Character => b"user-data-character",
        UserDataAssetKind::Persona => b"user-data-persona",
        UserDataAssetKind::Background => b"user-data-background",
        UserDataAssetKind::Asset => b"user-data-asset",
        UserDataAssetKind::UserImage => b"user-data-image",
        UserDataAssetKind::UserFile => b"user-data-file",
    }
}

fn thumbnail_original_revision_scope(kind: ThumbnailKind) -> &'static [u8] {
    match kind {
        ThumbnailKind::Avatar => b"thumbnail-avatar-original",
        ThumbnailKind::Persona => b"thumbnail-persona-original",
        ThumbnailKind::Background => b"thumbnail-background-original",
    }
}

fn io_error(path: &Path, error: std::io::Error, operation: &str) -> HostResourceStoreError {
    match error.kind() {
        std::io::ErrorKind::NotFound => HostResourceStoreError::not_found(format!(
            "Host resource not found: {}",
            path.display()
        )),
        std::io::ErrorKind::PermissionDenied => HostResourceStoreError::forbidden(format!(
            "Host resource is not readable: {}",
            path.display()
        )),
        _ => HostResourceStoreError::internal(format!(
            "Failed to {operation} host resource '{}': {}",
            path.display(),
            error
        )),
    }
}

fn host_resource_error_from_domain(error: DomainError) -> HostResourceStoreError {
    match error {
        DomainError::NotFound(message) => HostResourceStoreError::NotFound(message),
        error => HostResourceStoreError::Internal(error.to_string()),
    }
}

#[cfg(test)]
mod tests;
