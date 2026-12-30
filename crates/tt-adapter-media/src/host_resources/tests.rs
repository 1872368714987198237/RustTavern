use std::fs::FileTimes;

use image::codecs::gif::GifEncoder;
use image::{Frame, ImageBuffer, Rgb, Rgba};
use tt_contracts::range::parse_single_range_header;

use super::*;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(test_name: &str) -> Self {
        let mut path = std::env::temp_dir();
        path.push(format!("rusttavern-{test_name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn roots(root: &Path) -> HostResourceRoots {
    HostResourceRoots {
        user_css_file: root.join("_css").join("user.css"),
        characters_dir: root.join("characters"),
        avatars_dir: root.join("User Avatars"),
        backgrounds_dir: root.join("backgrounds"),
        assets_dir: root.join("assets"),
        user_images_dir: root.join("user").join("images"),
        user_files_dir: root.join("user").join("files"),
        thumbnails_bg_dir: root.join("thumbnails").join("bg"),
        thumbnails_avatar_dir: root.join("thumbnails").join("avatar"),
        thumbnails_persona_dir: root.join("thumbnails").join("persona"),
    }
}

#[test]
fn user_data_range_reads_only_requested_bytes() {
    let temp = TempDirGuard::new("host-resources-user-data-range");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let file = temp.path.join("backgrounds").join("a.bin");
    fs::create_dir_all(file.parent().expect("background parent")).expect("background dir");
    fs::write(&file, b"abcd").expect("background file");

    let range = parse_single_range_header("bytes=1-2", 4).expect("parse range");
    let bytes = store
        .open(HostResourceSourceRequest::UserData {
            kind: UserDataAssetKind::Background,
            relative_path: Path::new("a.bin"),
        })
        .expect("open range")
        .read(Some(range))
        .expect("read range");

    assert_eq!(bytes, b"bc");
}

#[cfg(unix)]
#[test]
fn user_data_symlink_to_external_file_is_allowed() {
    let temp = TempDirGuard::new("host-resources-user-data-symlink-allowed");
    let external = TempDirGuard::new("host-resources-user-data-symlink-external");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let outside = external.path.join("outside.txt");
    let link = temp.path.join("backgrounds").join("escape.txt");
    fs::create_dir_all(link.parent().expect("background parent")).expect("background dir");
    fs::write(&outside, b"secret").expect("outside file");
    std::os::unix::fs::symlink(&outside, &link).expect("symlink");

    let bytes = store
        .open(HostResourceSourceRequest::UserData {
            kind: UserDataAssetKind::Background,
            relative_path: Path::new("escape.txt"),
        })
        .expect("open symlinked file")
        .read(None)
        .expect("read symlinked file");

    assert_eq!(bytes, b"secret");
}

#[test]
fn animated_thumbnail_requests_return_original_asset() {
    let temp = TempDirGuard::new("host-resources-thumbnail-original");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let file = temp.path.join("characters").join("a.gif");
    fs::create_dir_all(file.parent().expect("characters parent")).expect("characters dir");
    fs::write(&file, b"gif").expect("gif file");

    let request = ThumbnailAssetRequest {
        kind: ThumbnailKind::Avatar,
        file: "a.gif".to_string(),
        selection: ThumbnailSelection::PreferGenerated,
    };
    let opened = store
        .open(HostResourceSourceRequest::Thumbnail(&request))
        .expect("thumbnail asset");
    assert_eq!(opened.metadata.content_type, "image/gif");
    let bytes = opened.read(None).expect("read thumbnail");

    assert_eq!(bytes, b"gif");
}

#[test]
fn static_thumbnail_returns_opened_cached_jpeg() {
    let temp = TempDirGuard::new("host-resources-thumbnail-generated");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let file = temp.path.join("characters").join("a.png");
    fs::create_dir_all(file.parent().expect("characters parent")).expect("characters dir");
    ImageBuffer::from_pixel(2, 2, Rgb([255u8, 0, 0]))
        .save(&file)
        .expect("source image");
    let request = ThumbnailAssetRequest {
        kind: ThumbnailKind::Avatar,
        file: "a.png".to_string(),
        selection: ThumbnailSelection::PreferGenerated,
    };

    let opened = store
        .open(HostResourceSourceRequest::Thumbnail(&request))
        .expect("open thumbnail");
    assert_eq!(opened.metadata.content_type, "image/jpeg");
    let bytes = opened.read(None).expect("read thumbnail");

    assert!(bytes.starts_with(&[0xff, 0xd8]));
}

#[test]
fn failed_thumbnail_generation_falls_back_before_representation_selection() {
    let temp = TempDirGuard::new("host-resources-thumbnail-fallback");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let file = temp.path.join("characters").join("a.png");
    fs::create_dir_all(file.parent().expect("characters parent")).expect("characters dir");
    fs::write(&file, b"not-an-image").expect("invalid source image");
    let request = ThumbnailAssetRequest {
        kind: ThumbnailKind::Avatar,
        file: "a.png".to_string(),
        selection: ThumbnailSelection::PreferGenerated,
    };

    let opened = store
        .open(HostResourceSourceRequest::Thumbnail(&request))
        .expect("fallback original");
    assert_eq!(opened.metadata.content_type, "image/png");
    assert_eq!(opened.read(None).expect("read original"), b"not-an-image");
}

#[test]
fn required_static_preview_decodes_an_animated_image_to_jpeg() {
    let temp = TempDirGuard::new("host-resources-thumbnail-required-static");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let file = temp.path.join("backgrounds").join("a.gif");
    fs::create_dir_all(file.parent().expect("background parent")).expect("background dir");
    let mut encoder = GifEncoder::new(fs::File::create(&file).expect("create gif"));
    encoder
        .encode_frame(Frame::new(ImageBuffer::from_pixel(
            2,
            2,
            Rgba([255u8, 0, 0, 255]),
        )))
        .expect("encode gif");
    drop(encoder);
    let request = ThumbnailAssetRequest {
        kind: ThumbnailKind::Background,
        file: "a.gif".to_string(),
        selection: ThumbnailSelection::RequireGenerated,
    };

    let opened = store
        .open(HostResourceSourceRequest::Thumbnail(&request))
        .expect("static preview");
    assert_eq!(opened.metadata.content_type, "image/jpeg");
    assert!(
        opened
            .read(None)
            .expect("read preview")
            .starts_with(&[0xff, 0xd8])
    );
}

#[test]
fn required_static_preview_fails_for_unsupported_video() {
    let temp = TempDirGuard::new("host-resources-thumbnail-required-video");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let file = temp.path.join("backgrounds").join("a.mp4");
    fs::create_dir_all(file.parent().expect("background parent")).expect("background dir");
    fs::write(&file, b"video").expect("video file");
    let request = ThumbnailAssetRequest {
        kind: ThumbnailKind::Background,
        file: "a.mp4".to_string(),
        selection: ThumbnailSelection::RequireGenerated,
    };

    let error = match store.open(HostResourceSourceRequest::Thumbnail(&request)) {
        Ok(_) => panic!("video cannot produce an image preview"),
        Err(error) => error,
    };

    assert!(matches!(error, HostResourceStoreError::Internal(_)));
}

#[test]
fn generated_thumbnail_revision_tracks_source_length_when_mtime_is_preserved() {
    let temp = TempDirGuard::new("host-resources-thumbnail-source-revision");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let file = temp.path.join("characters").join("a.png");
    fs::create_dir_all(file.parent().expect("characters parent")).expect("characters dir");
    ImageBuffer::from_pixel(2, 2, Rgb([255u8, 0, 0]))
        .save(&file)
        .expect("first source image");
    let request = ThumbnailAssetRequest {
        kind: ThumbnailKind::Avatar,
        file: "a.png".to_string(),
        selection: ThumbnailSelection::PreferGenerated,
    };

    let first = store
        .open(HostResourceSourceRequest::Thumbnail(&request))
        .expect("first thumbnail");
    let first_revision = first.metadata.revision.clone();
    let first_bytes = first.read(None).expect("first bytes");
    let source_metadata = fs::metadata(&file).expect("source metadata");
    let source_mtime = source_metadata.modified().expect("source mtime");

    let reopened = store
        .open(HostResourceSourceRequest::Thumbnail(&request))
        .expect("reopen thumbnail");
    assert_eq!(reopened.metadata.revision, first_revision);

    ImageBuffer::from_pixel(3, 2, Rgb([0u8, 0, 255]))
        .save(&file)
        .expect("replacement source image");
    fs::OpenOptions::new()
        .write(true)
        .open(&file)
        .expect("open replacement source")
        .set_times(FileTimes::new().set_modified(source_mtime))
        .expect("preserve source mtime");
    assert_ne!(
        fs::metadata(&file).expect("replacement metadata").len(),
        source_metadata.len()
    );

    let changed = store
        .open(HostResourceSourceRequest::Thumbnail(&request))
        .expect("changed thumbnail");
    assert_ne!(changed.metadata.revision, first_revision);
    assert_ne!(changed.read(None).expect("changed bytes"), first_bytes);
}

#[test]
fn source_revision_is_stable_across_reopen() {
    let temp = TempDirGuard::new("host-resources-stable-revision");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let file = temp.path.join("backgrounds").join("a.bin");
    fs::create_dir_all(file.parent().expect("background parent")).expect("background dir");
    fs::write(&file, b"abcd").expect("background file");
    let request = || HostResourceSourceRequest::UserData {
        kind: UserDataAssetKind::Background,
        relative_path: Path::new("a.bin"),
    };

    let first = store.open(request()).expect("first");
    let second = store.open(request()).expect("second");

    assert_eq!(first.metadata.revision, second.metadata.revision);
}

#[test]
fn opened_handle_keeps_metadata_and_body_on_atomic_replacement() {
    let temp = TempDirGuard::new("host-resources-open-handle-replacement");
    let store = FilesystemHostResourceStore::new(roots(&temp.path));
    let file = temp.path.join("backgrounds").join("a.bin");
    let replacement = temp.path.join("backgrounds").join("replacement.bin");
    fs::create_dir_all(file.parent().expect("background parent")).expect("background dir");
    fs::write(&file, b"old").expect("old file");
    fs::write(&replacement, b"newer").expect("new file");

    let opened = store
        .open(HostResourceSourceRequest::UserData {
            kind: UserDataAssetKind::Background,
            relative_path: Path::new("a.bin"),
        })
        .expect("open old");
    tt_adapter_storage_core::file_system::replace_file_with_fallback_sync(&replacement, &file)
        .expect("replace path");

    assert_eq!(opened.metadata.content_length, 3);
    assert_eq!(opened.read(None).expect("read old handle"), b"old");
}

#[test]
fn full_read_rejects_in_place_growth() {
    use std::io::Write as _;

    let temp = TempDirGuard::new("host-resources-in-place-growth");
    let file_path = temp.path.join("growing.bin");
    fs::write(&file_path, b"old").expect("initial file");
    let body = FileHostResourceBody {
        path: file_path.clone(),
        file: fs::File::open(&file_path).expect("open initial file"),
        content_length: 3,
        last_modified: fs::metadata(&file_path)
            .expect("initial metadata")
            .modified()
            .expect("initial mtime"),
    };
    fs::OpenOptions::new()
        .append(true)
        .open(&file_path)
        .expect("open append handle")
        .write_all(b"new content that must not be read")
        .expect("grow file");

    let error = Box::new(body)
        .read(None)
        .expect_err("in-place growth must fail");

    assert!(matches!(error, HostResourceStoreError::Internal(_)));
}
