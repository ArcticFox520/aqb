//! Portable data-root resolution shared by the desktop and server entrypoints.
//!
//! Precedence: explicit caller override > `AQB_NEXT_DATA_DIR` > `portable.flag`
//! next to the executable (`<exe_dir>/aqb-data/<entry>`) > platform default.
//! Desktop and server always use distinct portable roots under `aqb-data/`.

use std::path::{Path, PathBuf};

pub const PORTABLE_FLAG: &str = "portable.flag";

/// Directory containing the running executable, if it can be determined.
pub fn executable_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
}

/// Portable data root for `entry` (`desktop` or `server`) when the portable
/// flag exists next to the executable.
pub fn portable_data_root(executable_dir: &Path, entry: &str) -> Option<PathBuf> {
    if !executable_dir.join(PORTABLE_FLAG).is_file() {
        return None;
    }
    Some(executable_dir.join("aqb-data").join(entry))
}

/// Resolve a data root with documented precedence.
pub fn resolve_data_root(
    explicit: Option<PathBuf>,
    env_override: Option<PathBuf>,
    default_root: PathBuf,
    executable_dir: Option<&Path>,
    entry: &str,
) -> PathBuf {
    if let Some(explicit) = explicit {
        return explicit;
    }
    if let Some(env_override) = env_override {
        return env_override;
    }
    if let Some(executable_dir) = executable_dir {
        if let Some(root) = portable_data_root(executable_dir, entry) {
            return root;
        }
    }
    default_root
}

fn env_data_dir() -> Option<PathBuf> {
    std::env::var("AQB_NEXT_DATA_DIR")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Resolve the desktop data root from an explicit app-data default.
pub fn resolve_desktop_data_root(
    default_root: PathBuf,
    env_override: Option<PathBuf>,
    executable_dir: Option<&Path>,
) -> PathBuf {
    resolve_data_root(None, env_override, default_root, executable_dir, "desktop")
}

/// Resolve the desktop data root using the current process environment.
pub fn desktop_data_root(default_root: PathBuf) -> PathBuf {
    resolve_desktop_data_root(default_root, env_data_dir(), executable_dir().as_deref())
}

/// Resolve the server data root using the current process environment.
pub fn server_data_root(default_root: PathBuf) -> PathBuf {
    resolve_data_root(
        None,
        env_data_dir(),
        default_root,
        executable_dir().as_deref(),
        "server",
    )
}

/// Resolve a server data root from injected values (used by configuration
/// sources and tests).
pub fn resolve_server_data_root(
    default_root: PathBuf,
    env_override: Option<PathBuf>,
    executable_dir: Option<&Path>,
) -> PathBuf {
    resolve_data_root(None, env_override, default_root, executable_dir, "server")
}
