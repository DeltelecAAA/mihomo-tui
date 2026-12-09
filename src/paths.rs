//! Filesystem layout for the application.
//!
//! Everything the app owns lives under a single root directory so that it can
//! be backed up, inspected, or deleted without hunting for stray files:
//!
//! ```text
//! <root>/
//!   settings.yaml        user settings (ports, secret, core path, ...)
//!   profiles.yaml        subscription index (name, url, traffic, timestamps)
//!   profiles/<uid>.yaml  raw subscription payloads, one file per profile
//!   runtime/config.yaml  config generated for the mihomo core
//!   runtime/             the core's working directory (-d): cache.db, geo files
//!   logs/app.log         application log
//! ```

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};

/// Directory name used under the platform config base directory.
pub const APP_DIR_NAME: &str = "mihomo-tui";
/// Environment variable that overrides the root directory (same as `--config-dir`).
pub const CONFIG_DIR_ENV: &str = "MIHOMO_TUI_CONFIG_DIR";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub root: PathBuf,
    pub profiles: PathBuf,
    pub runtime: PathBuf,
    pub logs: PathBuf,
    pub settings_file: PathBuf,
    pub index_file: PathBuf,
    pub runtime_config: PathBuf,
    pub app_log: PathBuf,
    /// stdout/stderr of the detached core.
    pub core_log: PathBuf,
}

impl Paths {
    /// Resolve the layout.
    ///
    /// Precedence: explicit flag, `MIHOMO_TUI_CONFIG_DIR`, a portable marker
    /// next to the binary, then the platform default. The marker sits below the
    /// two explicit overrides because those are per-invocation, while the marker
    /// describes *this copy* of the program.
    pub fn resolve(explicit: Option<&Path>) -> Result<Self> {
        let root = match explicit {
            Some(path) => absolutize(path)?,
            None => match std::env::var_os(CONFIG_DIR_ENV) {
                Some(value) if !value.is_empty() => absolutize(Path::new(&value))?,
                _ => match portable_root() {
                    Some(root) => root,
                    None => platform_root()?,
                },
            },
        };
        Ok(Self::with_root(root))
    }

    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            profiles: root.join("profiles"),
            runtime: root.join("runtime"),
            logs: root.join("logs"),
            settings_file: root.join("settings.yaml"),
            index_file: root.join("profiles.yaml"),
            runtime_config: root.join("runtime").join("config.yaml"),
            app_log: root.join("logs").join("app.log"),
            core_log: root.join("logs").join("core.log"),
            root,
        }
    }

    /// Create every directory the app writes to.
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [&self.root, &self.profiles, &self.runtime, &self.logs] {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("cannot create directory {}", dir.display()))?;
        }
        Ok(())
    }

    /// `~`-abbreviated form, for display only.
    pub fn display_root(&self) -> String {
        if let Some(home) = home_dir()
            && let Ok(rest) = self.root.strip_prefix(&home)
        {
            return format!("~{}", separator()).to_string() + &rest.display().to_string();
        }
        self.root.display().to_string()
    }
}

fn separator() -> char {
    if cfg!(windows) { '\\' } else { '/' }
}

fn home_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    } else {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

fn xdg_config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn platform_root() -> Result<PathBuf> {
    if cfg!(windows) {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|home| home.join("AppData").join("Roaming")))
            .context("cannot determine %APPDATA%; pass --config-dir explicitly")?;
        return Ok(base.join(APP_DIR_NAME));
    }
    if cfg!(target_os = "macos") {
        if let Some(xdg) = xdg_config_home() {
            return Ok(xdg.join(APP_DIR_NAME));
        }
        let home = home_dir().context("cannot determine $HOME; pass --config-dir explicitly")?;
        return Ok(home
            .join("Library")
            .join("Application Support")
            .join(APP_DIR_NAME));
    }
    if let Some(xdg) = xdg_config_home() {
        return Ok(xdg.join(APP_DIR_NAME));
    }
    let home = home_dir().context("cannot determine $HOME; pass --config-dir explicitly")?;
    Ok(home.join(".config").join(APP_DIR_NAME))
}

/// Turn a possibly relative path into an absolute one without requiring the
/// path to exist yet. `.` and `..` components are resolved lexically, and a
/// leading `~` is the home directory (the shell does not expand it for us
/// because the path arrives through a TUI text field, not a command line).
pub fn absolutize(path: &Path) -> Result<PathBuf> {
    let expanded = expand_home(path);
    let path = expanded.as_path();
    let base = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .context("cannot determine the current directory")?
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in base.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    Ok(out)
}

/// Replace a leading `~` with the home directory, leaving anything else alone.
fn expand_home(path: &Path) -> PathBuf {
    let Some(rest) = path
        .to_str()
        .filter(|text| *text == "~" || text.starts_with("~/") || text.starts_with("~\\"))
    else {
        return path.to_path_buf();
    };
    let Some(home) = home_dir() else {
        return path.to_path_buf();
    };
    let rest = rest.trim_start_matches('~');
    home.join(rest.trim_start_matches(['/', '\\']))
}

/// The binary name of the mihomo core on this platform.
pub fn core_binary_name() -> &'static str {
    if cfg!(windows) {
        "mihomo.exe"
    } else {
        "mihomo"
    }
}

/// Where a bundled core may live, in search order.
///
/// The folder next to the executable comes first: that is what makes a portable
/// `zip` work — drop `mihomo-tui` and `mihomo` in the same directory and run it,
/// with no settings and no `PATH` surgery.
pub fn bundled_core_candidates(root: &Path) -> Vec<PathBuf> {
    let name = core_binary_name();
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("bin").join(name));
        candidates.push(dir.join(name));
    }
    candidates.push(root.join("bin").join(name));
    candidates.push(root.join(name));
    candidates.push(PathBuf::from(name));
    candidates
}

/// Name of the marker file that makes an installation portable.
///
/// A copy of the program with a file called `portable` (or `portable.txt`) next
/// to the binary keeps its settings, subscriptions and runtime config in `data/`
/// beside it, instead of the platform directory. That is what makes "unzip and
/// double-click" behave the way people expect, and it costs a stray `data/`
/// directory nothing when the marker is absent.
pub const PORTABLE_MARKER: &str = "portable";

/// The portable config directory, when this copy is marked as portable.
fn portable_root() -> Option<PathBuf> {
    portable_root_from(std::env::current_exe().ok()?.parent()?)
}

/// The marker rule on its own, so it can be tested without moving the binary.
fn portable_root_from(dir: &Path) -> Option<PathBuf> {
    let marked = [PORTABLE_MARKER, "portable.txt"]
        .iter()
        .any(|name| dir.join(name).is_file());
    marked.then(|| dir.join("data"))
}

/// Read a file, returning `None` when it does not exist.
pub fn read_optional(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("cannot read {}", path.display())),
    }
}

/// Write a file atomically: a sibling temporary file is written first and then
/// renamed over the target, so a crash or full disk never leaves a truncated
/// config behind.
pub fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    write_atomic_inner(path, contents, false)
}

/// Like [`write_atomic`], but restricts file permissions to owner-only (`0o600`
/// on Unix) from creation so files holding secrets or proxy credentials are
/// never briefly world-readable.
pub fn write_atomic_private(path: &Path, contents: &str) -> Result<()> {
    write_atomic_inner(path, contents, true)
}

fn write_atomic_inner(path: &Path, contents: &str, private: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create directory {}", parent.display()))?;
    }
    let tmp = path.with_extension(format!(
        "tmp{}",
        std::process::id() % 1000 + fastrand::u32(0..1000)
    ));
    write_temp_file(&tmp, contents, private)?;
    // Windows rename fails when the destination is open; retry briefly.
    let mut last_err = None;
    for _ in 0..10 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                last_err = Some(err);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    let err = last_err.expect("rename was attempted");
    Err(err).with_context(|| format!("cannot replace {}", path.display()))
}

fn write_temp_file(tmp: &Path, contents: &str, private: bool) -> Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = options
        .open(tmp)
        .with_context(|| format!("cannot write {}", tmp.display()))?;
    file.write_all(contents.as_bytes())
        .with_context(|| format!("cannot write {}", tmp.display()))?;
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_under_root() {
        let paths = Paths::with_root("/tmp/x");
        assert_eq!(paths.profiles, PathBuf::from("/tmp/x/profiles"));
        assert_eq!(
            paths.runtime_config,
            PathBuf::from("/tmp/x/runtime/config.yaml")
        );
    }

    #[test]
    fn absolutize_resolves_relative_components() {
        let base = std::env::current_dir().unwrap();
        let resolved = absolutize(Path::new("a/./b/../c")).unwrap();
        assert_eq!(resolved, base.join("a").join("c"));
    }

    #[test]
    fn a_portable_marker_moves_the_config_next_to_the_binary() {
        let plain = tempfile::tempdir().unwrap();
        assert_eq!(portable_root_from(plain.path()), None);

        let marked = tempfile::tempdir().unwrap();
        std::fs::write(marked.path().join(PORTABLE_MARKER), b"").unwrap();
        assert_eq!(
            portable_root_from(marked.path()),
            Some(marked.path().join("data"))
        );

        // `portable.txt` is accepted as well: a text editor on Windows cannot
        // easily create an extensionless file, and renaming it should not
        // silently turn the portability off.
        let renamed = tempfile::tempdir().unwrap();
        std::fs::write(renamed.path().join("portable.txt"), b"").unwrap();
        assert_eq!(
            portable_root_from(renamed.path()),
            Some(renamed.path().join("data"))
        );
    }

    #[test]
    fn a_leading_tilde_is_the_home_directory() {
        // The path arrives from a text field, so nothing expanded it for us.
        let resolved = absolutize(Path::new("~/configs/x.yaml")).unwrap();
        assert!(resolved.is_absolute(), "{}", resolved.display());
        assert!(!resolved.to_string_lossy().contains('~'));
        assert_eq!(resolved.file_name().unwrap(), "x.yaml");
        // A `~` that is part of a name must stay where it is.
        assert_eq!(
            absolutize(Path::new("backup~1.yaml")).unwrap(),
            std::env::current_dir().unwrap().join("backup~1.yaml")
        );
    }

    #[test]
    fn atomic_write_replaces_contents() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nested").join("config.yaml");
        write_atomic(&file, "first").unwrap();
        write_atomic(&file, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "second");
    }

    #[test]
    fn write_atomic_keeps_no_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.yaml");
        write_atomic(&file, "a").unwrap();
        let leftovers = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(leftovers, 1);
    }
}
