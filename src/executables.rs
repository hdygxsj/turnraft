//! Look up launchers without sourcing shell profiles or invoking a client.
//! Keep the symlink name (npm and other shims can dispatch on argv[0]).
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) struct Search(Vec<(PathBuf, &'static str)>);

pub(crate) struct Launcher {
    pub bin: PathBuf,
    pub source: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Problem {
    Invalid,
    Relative,
    Missing,
    NotExecutable,
}

impl Problem {
    pub fn status(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Relative => "relative",
            Self::Missing => "missing",
            Self::NotExecutable => "not_executable",
        }
    }
}

fn executable(file: &Path) -> Result<(), Problem> {
    let meta = fs::metadata(file).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Problem::Missing,
        _ => Problem::NotExecutable,
    })?;
    if !meta.is_file() {
        return Err(Problem::NotExecutable);
    }
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    rustix::fs::access(file, rustix::fs::Access::EXEC_OK).map_err(|_| Problem::NotExecutable)?;
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "linux"))))]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return Err(Problem::NotExecutable);
        }
    }
    Ok(())
}

impl Search {
    fn inherited() -> Self {
        Self(
            env::split_paths(&env::var_os("PATH").unwrap_or_default())
                .filter(|p| p.is_absolute())
                .map(|p| (p, "path"))
                .collect(),
        )
    }

    fn system(&mut self) {
        for path in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
            self.0.push((PathBuf::from(path), "system"));
        }
    }

    fn user(&mut self, folders: &[&str]) {
        let Some(home) = dirs::home_dir().filter(|p| p.is_absolute()) else {
            return;
        };
        // Such a directory cannot be represented in a colon-separated PATH.
        if env::join_paths([&home]).is_err() {
            return;
        }
        for sub in folders {
            self.0.push((home.join(sub), "user"));
        }
        if let Ok(nodes) = fs::read_dir(home.join(".nvm/versions/node")) {
            let mut nodes = nodes
                .flatten()
                .filter_map(|e| {
                    let v =
                        semver::Version::parse(e.file_name().to_str()?.strip_prefix('v')?).ok()?;
                    Some((v, e.path().join("bin")))
                })
                .collect::<Vec<_>>();
            nodes.sort_by(|a, b| b.0.cmp(&a.0));
            self.0.extend(nodes.into_iter().map(|(_, p)| (p, "nvm")));
        }
    }

    pub fn teams() -> Self {
        let mut dirs = Self::inherited();
        dirs.user(&[".local/bin", ".opencode/bin", ".bun/bin", ".volta/bin"]);
        dirs.system();
        dirs
    }

    pub fn mcp() -> Self {
        let mut dirs = Self::inherited();
        // Keep existing PATH and Homebrew choices ahead of new Finder fallbacks.
        dirs.system();
        dirs.user(&[".local/bin", ".bun/bin", ".volta/bin"]);
        dirs
    }

    pub fn find(&self, name: &str) -> Result<Launcher, Problem> {
        if name.trim().is_empty() || name.chars().any(char::is_control) {
            return Err(Problem::Invalid);
        }
        let file = Path::new(name);
        if file.is_absolute() {
            executable(file)?;
            return Ok(Launcher {
                bin: file.into(),
                source: "absolute",
            });
        }
        if name.contains('/') || matches!(name, "." | "..") {
            return Err(Problem::Relative);
        }
        let mut problem = Problem::Missing;
        for (dir, source) in &self.0 {
            let bin = dir.join(file);
            match executable(&bin) {
                Ok(()) => return Ok(Launcher { bin, source }),
                Err(Problem::Missing) => (),
                Err(e) => problem = e,
            }
        }
        Err(problem)
    }

    // A fallback npm launcher needs its matching node. Never add a directory
    // supplied by an absolute MCP command to the child's search path.
    pub fn path(&self, launcher: &Launcher) -> Result<OsString, env::JoinPathsError> {
        let first = launcher
            .bin
            .parent()
            .filter(|_| launcher.source != "absolute");
        env::join_paths(
            first.into_iter().chain(
                self.0
                    .iter()
                    .map(|(dir, _)| dir.as_path())
                    .filter(|dir| Some(*dir) != first),
            ),
        )
    }
}
