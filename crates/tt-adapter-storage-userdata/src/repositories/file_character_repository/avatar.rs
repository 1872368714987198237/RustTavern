use std::path::Path;

use tokio::fs;
use tt_domain::errors::DomainError;
use tt_ports::repositories::character_repository::{
    CHARACTER_CREATE_WARNING_AVATAR_IMPORT_FAILED, CharacterCreateWarning, ImageCrop,
};

use crate::png_card_metadata::{process_avatar_image, write_character_data_to_png};

use super::FileCharacterRepository;

pub(super) struct CreateAvatarCarrier {
    image_data: Vec<u8>,
    can_fallback_to_default: bool,
    warnings: Vec<CharacterCreateWarning>,
}

fn is_png_bytes(image_data: &[u8]) -> bool {
    const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    image_data.starts_with(&PNG_SIGNATURE)
}

fn avatar_import_warning(message: impl Into<String>) -> CharacterCreateWarning {
    CharacterCreateWarning {
        code: CHARACTER_CREATE_WARNING_AVATAR_IMPORT_FAILED.to_string(),
        message: message.into(),
    }
}

impl FileCharacterRepository {
    pub(super) async fn default_create_avatar_carrier(
        &self,
    ) -> Result<CreateAvatarCarrier, DomainError> {
        Ok(CreateAvatarCarrier {
            image_data: self.read_default_avatar().await?,
            can_fallback_to_default: false,
            warnings: Vec::new(),
        })
    }

    pub(super) async fn resolve_create_avatar_carrier(
        &self,
        avatar_path: Option<&Path>,
        crop: Option<ImageCrop>,
    ) -> Result<CreateAvatarCarrier, DomainError> {
        let Some(path) = avatar_path else {
            return self.default_create_avatar_carrier().await;
        };

        let file_data = match fs::read(path).await {
            Ok(file_data) => file_data,
            Err(error) => {
                tracing::warn!(
                    "Failed to read avatar file for character create {}: {}. Using default avatar.",
                    path.display(),
                    error
                );
                let mut carrier = self.default_create_avatar_carrier().await?;
                carrier.warnings.push(avatar_import_warning(
                    "Uploaded avatar could not be read; default avatar was used.",
                ));
                return Ok(carrier);
            }
        };

        if crop.is_none() && is_png_bytes(&file_data) {
            return Ok(CreateAvatarCarrier {
                image_data: file_data,
                can_fallback_to_default: true,
                warnings: Vec::new(),
            });
        }

        let raw_png_candidate = is_png_bytes(&file_data).then(|| file_data.clone());

        match process_avatar_image(file_data, crop).await {
            Ok(image_data) => Ok(CreateAvatarCarrier {
                image_data,
                can_fallback_to_default: true,
                warnings: Vec::new(),
            }),
            Err(error) => {
                let Some(image_data) = raw_png_candidate else {
                    tracing::warn!(
                        "Failed to process avatar file for character create {}: {}. Using default avatar.",
                        path.display(),
                        error
                    );
                    let mut carrier = self.default_create_avatar_carrier().await?;
                    carrier.warnings.push(avatar_import_warning(
                        "Uploaded avatar could not be processed; default avatar was used.",
                    ));
                    return Ok(carrier);
                };

                tracing::warn!(
                    "Failed to process avatar file for character create {}: {}. Trying raw PNG bytes before default avatar fallback.",
                    path.display(),
                    error
                );
                Ok(CreateAvatarCarrier {
                    image_data,
                    can_fallback_to_default: true,
                    warnings: vec![avatar_import_warning(
                        "Uploaded avatar could not be processed; original PNG bytes were used.",
                    )],
                })
            }
        }
    }

    pub(super) async fn write_create_character_png(
        &self,
        mut carrier: CreateAvatarCarrier,
        json_data: &str,
    ) -> Result<(Vec<u8>, Vec<CharacterCreateWarning>), DomainError> {
        match write_character_data_to_png(&carrier.image_data, json_data) {
            Ok(image_data) => Ok((image_data, carrier.warnings)),
            Err(error) if carrier.can_fallback_to_default => {
                tracing::warn!(
                    "Failed to write character metadata to uploaded avatar: {}. Using default avatar.",
                    error
                );
                let default_avatar = self.read_default_avatar().await?;
                carrier.warnings.push(avatar_import_warning(
                    "Uploaded avatar could not store character data; default avatar was used.",
                ));
                let image_data = write_character_data_to_png(&default_avatar, json_data)?;
                Ok((image_data, carrier.warnings))
            }
            Err(error) => Err(error),
        }
    }
}
