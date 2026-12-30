use std::path::{Path, PathBuf};
use tokio::fs::create_dir_all;
use tt_domain::errors::DomainError;

mod io;
mod replace;

pub use io::{
    delete_file, list_files_with_extension, read_json_file, unique_temp_path, write_json_file,
    write_json_file_sync,
};
pub use replace::{
    move_file_no_replace_with_fallback, replace_file_with_fallback,
    replace_file_with_fallback_sync,
};

/// Represents the application data directory structure
pub struct DataDirectory {
    root: PathBuf,
    default_user: PathBuf,
    rusttavern: PathBuf,
    extension_sources: PathBuf,
    local_extension_sources: PathBuf,
    global_extension_sources: PathBuf,
    global_extensions: PathBuf,
    characters: PathBuf,
    chats: PathBuf,
    settings: PathBuf,
    user_data: PathBuf,
    default_avatar: PathBuf,
    groups: PathBuf,
    group_chats: PathBuf,
    backups: PathBuf,
}

impl DataDirectory {
    /// Create a new DataDirectory instance
    pub fn new(root: PathBuf) -> Self {
        let default_user = root.join("default-user");
        let rusttavern = root.join("_tauritavern");
        let extension_sources = rusttavern.join("extension-sources");
        let local_extension_sources = extension_sources.join("local");
        let global_extension_sources = extension_sources.join("global");
        let global_extensions = root.join("extensions").join("third-party");
        let characters = default_user.join("characters");
        let chats = default_user.join("chats");
        let settings = default_user.clone();
        let user_data = default_user.clone();
        let default_avatar = default_user
            .join("characters")
            .join("default_Seraphina.png");
        let groups = default_user.join("groups");
        let group_chats = default_user.join("group chats");
        let backups = default_user.join("backups");

        Self {
            root,
            default_user,
            rusttavern,
            extension_sources,
            local_extension_sources,
            global_extension_sources,
            global_extensions,
            characters,
            chats,
            settings,
            user_data,
            default_avatar,
            groups,
            group_chats,
            backups,
        }
    }

    /// Initialize the data directory structure
    pub async fn initialize(&self) -> Result<(), DomainError> {
        tracing::debug!("Initializing data directory at: {:?}", self.root);

        // Create main directories
        self.create_directory(&self.root).await?;
        self.create_directory(&self.default_user).await?;
        self.create_directory(&self.rusttavern).await?;
        self.create_directory(&self.extension_sources).await?;
        self.create_directory(&self.local_extension_sources).await?;
        self.create_directory(&self.global_extension_sources)
            .await?;
        self.create_directory(&self.global_extensions).await?;

        // Create default user subdirectories
        let default_user_dirs = [
            "characters",
            "chats",
            "User Avatars",
            "backgrounds",
            "thumbnails",
            "thumbnails/bg",
            "thumbnails/avatar",
            "thumbnails/persona",
            "worlds",
            "user",
            "user/images",
            "groups",
            "group chats",
            "backups",
            "NovelAI Settings",
            "KoboldAI Settings",
            "OpenAI Settings",
            "TextGen Settings",
            "themes",
            "movingUI",
            "extensions",
            "instruct",
            "context",
            "QuickReplies",
            "assets",
            "user/workflows",
            "user/files",
            "vectors",
            "sysprompt",
            "reasoning",
        ];

        for dir in default_user_dirs.iter() {
            self.create_directory(&self.default_user.join(dir)).await?;
        }

        tracing::debug!("Data directory initialized successfully");
        Ok(())
    }

    /// Create a directory if it doesn't exist
    async fn create_directory(&self, path: &Path) -> Result<(), DomainError> {
        if !path.exists() {
            tracing::info!("Creating directory: {:?}", path);
            create_dir_all(path).await.map_err(|e| {
                tracing::error!("Failed to create directory {:?}: {}", path, e);
                DomainError::InternalError(format!("Failed to create directory: {}", e))
            })?;
        }
        Ok(())
    }

    /// Get the default user directory
    pub fn default_user(&self) -> &Path {
        &self.default_user
    }

    /// Get the data root directory
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Get the extension source state root directory
    pub fn extension_sources(&self) -> &Path {
        &self.extension_sources
    }

    /// Get the global third-party extensions directory
    pub fn global_extensions(&self) -> &Path {
        &self.global_extensions
    }

    /// Get the characters directory
    pub fn characters(&self) -> &Path {
        &self.characters
    }

    /// Get the chats directory
    pub fn chats(&self) -> &Path {
        &self.chats
    }

    /// Get the settings directory
    pub fn settings(&self) -> &Path {
        &self.settings
    }

    /// Get the user data directory
    pub fn user_data(&self) -> &Path {
        &self.user_data
    }

    /// Get the default avatar path
    pub fn default_avatar(&self) -> &Path {
        &self.default_avatar
    }

    /// Get the groups directory
    pub fn groups(&self) -> &Path {
        &self.groups
    }

    /// Get the group chats directory
    pub fn group_chats(&self) -> &Path {
        &self.group_chats
    }

    /// Get the chat backups directory
    pub fn backups(&self) -> &Path {
        &self.backups
    }
}

#[cfg(test)]
mod tests;
