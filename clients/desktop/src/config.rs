//! The client's own connection file, next to the other apps' config:
//! `%APPDATA%\RustTavernDesktop\config.json` on Windows,
//! `~/.config/RustTavernDesktop/config.json` on Linux,
//! `~/Library/Application Support/RustTavernDesktop/config.json` on macOS.

use std::path::PathBuf;

use crate::api::Connection;

pub fn path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("APPDATA") {
        return Some(
            PathBuf::from(dir)
                .join("RustTavernDesktop")
                .join("config.json"),
        );
    }
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME")
        && !dir.is_empty()
    {
        return Some(
            PathBuf::from(dir)
                .join("RustTavernDesktop")
                .join("config.json"),
        );
    }
    let home = std::env::var_os("HOME")?;
    if cfg!(target_os = "macos") {
        Some(
            PathBuf::from(home)
                .join("Library/Application Support/RustTavernDesktop")
                .join("config.json"),
        )
    } else {
        Some(
            PathBuf::from(home)
                .join(".config/RustTavernDesktop")
                .join("config.json"),
        )
    }
}

/// The saved connection, or the local default for a first start. A file
/// that does not parse is reported instead of being overwritten silently.
pub fn load() -> Result<Connection, String> {
    let Some(path) = path() else {
        return Ok(Connection::local());
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Connection::local()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

pub fn save(connection: &Connection) -> Result<(), String> {
    let path = path().ok_or("no config directory: HOME is not set")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_string_pretty(connection).map_err(|error| error.to_string())?;
    std::fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))
}
