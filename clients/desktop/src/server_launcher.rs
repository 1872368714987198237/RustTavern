//! Starts a local `rusttavern` next to this client, so the desktop app runs
//! on its own: the server binary is looked up beside the client's executable
//! and then on `PATH`, spawned with `--no-open-browser`, and terminated when
//! the client exits.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::api::Connection;

/// The server's file name on this platform (`rusttavern.exe` on Windows).
pub const BINARY: &str = if cfg!(windows) {
    "rusttavern.exe"
} else {
    "rusttavern"
};

/// A running server. Terminating it is the job of `Drop`, so the server
/// lives exactly as long as the client.
#[derive(Debug)]
pub struct Server {
    child: Child,
}

impl Drop for Server {
    fn drop(&mut self) {
        // No signal crate: `kill` is TerminateProcess on Windows and SIGKILL
        // on Unix. The server writes its files atomically, so nothing is left
        // half-written; `wait` reaps it.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `true` when `path` is a file this user can run.
fn runnable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Where the server is: beside the client (`exe_dir`), then the first hit
/// on `path`. `path` is split the way the platform does it.
pub fn resolve(exe_dir: Option<&Path>, path: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(beside) = exe_dir.map(|dir| dir.join(BINARY))
        && runnable(&beside)
    {
        return Some(beside);
    }
    std::env::split_paths(path?)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(BINARY))
        .find(|candidate| runnable(candidate))
}

/// The server this client would start, if one is installed.
pub fn binary() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let path = std::env::var_os("PATH");
    resolve(exe_dir.as_deref(), path.as_deref())
}

/// Starts the server on the connection's port, without opening a browser.
/// The binary's own folder is its working directory: that is where its
/// `config.yaml`, resources and data live by default.
pub fn start(connection: &Connection) -> Result<Server, String> {
    let binary = binary().ok_or_else(|| {
        format!("找不到 {BINARY}：把它放在 rusttavern-desktop 的旁边，或加入 PATH")
    })?;
    let mut command = Command::new(&binary);
    command
        .arg("--no-open-browser")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(port) = connection.port() {
        command.arg("--port").arg(port.to_string());
    }
    let child = command
        .spawn()
        .map_err(|error| format!("{}: {error}", binary.display()))?;
    Ok(Server { child })
}

/// The server for a client whose saved connection asks for one. A missing
/// binary is not an error here: the client simply connects to whatever
/// listens, as it does without the option.
pub fn auto_start(connection: &Connection) -> Option<Server> {
    if !connection.launch_server || binary().is_none() {
        return None;
    }
    start(connection).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rusttavern-desktop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A stand-in server file: executable on Unix, a plain file on Windows.
    fn touch(path: &Path) {
        std::fs::write(path, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn path_of(dirs: &[&Path]) -> std::ffi::OsString {
        std::env::join_paths(dirs.iter().map(|dir| dir.to_path_buf())).unwrap()
    }

    #[test]
    fn the_server_is_found_beside_the_client_before_the_path() {
        let home = temp_dir("beside-home");
        let elsewhere = temp_dir("beside-elsewhere");
        let empty = temp_dir("beside-empty");
        touch(&home.join(BINARY));
        touch(&elsewhere.join(BINARY));
        let path = path_of(&[&elsewhere, &empty]);
        let found = resolve(Some(&home), Some(&path));
        let beside = resolve(Some(&empty), Some(&path));
        let unnamed = resolve(None, Some(&path));
        let missed = resolve(Some(&empty), Some(&path_of(&[&empty])));
        let nowhere = resolve(None, None);
        for dir in [&home, &elsewhere, &empty] {
            let _ = std::fs::remove_dir_all(dir);
        }
        assert_eq!(found, Some(home.join(BINARY)));
        // Not beside the client: the first folder on `path` that has it.
        assert_eq!(beside, Some(elsewhere.join(BINARY)));
        assert_eq!(unnamed, Some(elsewhere.join(BINARY)));
        assert_eq!(missed, None);
        assert_eq!(nowhere, None);
    }

    #[cfg(unix)]
    #[test]
    fn only_runnable_files_count() {
        let home = temp_dir("runnable");
        // Present but not executable, or a folder of that name.
        std::fs::write(home.join(BINARY), b"").unwrap();
        let plain = resolve(Some(&home), Some(&path_of(&[&home])));
        std::fs::remove_file(home.join(BINARY)).unwrap();
        std::fs::create_dir(home.join(BINARY)).unwrap();
        let folder = resolve(Some(&home), Some(&path_of(&[&home])));
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!((plain, folder), (None, None));
    }

    #[cfg(unix)]
    #[test]
    fn dropping_the_server_terminates_it() {
        let child = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn a stand-in server");
        let pid = child.id();
        drop(Server { child });
        // Linux has no `kill(0)` in std: a reaped process has no proc entry.
        let mut gone = false;
        for _ in 0..50 {
            if !Path::new(&format!("/proc/{pid}")).exists() {
                gone = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(gone, "the stand-in server {pid} outlived the client");
    }
}
