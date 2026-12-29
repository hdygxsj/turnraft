use super::*;
const INVALID: &str = "Invalid member settings lock";

// A shared lease spans the final two checks and the actual client request.
// Native writes through Turnraft fail promptly instead of blocking the UI.
fn lease(directory: &Path, agent: &str, write: bool) -> Result<File> {
    let name = match agent {
        "codex" => "Codex",
        "opencode" => "OpenCode",
        "claude" => "Claude Code",
        _ => bail!("Unsupported member settings"),
    };
    private_dir(directory)?;
    let path = directory.join(format!("{agent}-use.lock"));
    ensure!(!path.is_symlink(), INVALID);
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    if write {
        file.try_lock()
            .with_context(|| format!("{name} member is using the settings"))?;
    } else {
        file.try_lock_shared()
            .with_context(|| format!("{name} settings are being changed. Refresh first."))?;
    }
    Ok(file)
}

pub(crate) fn read_guard(agent: &str) -> Result<File> {
    lease(
        &dirs::home_dir().context(INVALID)?.join(".turnraft"),
        agent,
        false,
    )
}

pub(super) fn write_guard(config: &Config) -> Result<File> {
    let mut dir = config.storage.parent().context(INVALID)?;
    if dir.ends_with(".turnraft/files") {
        dir = dir.parent().context(INVALID)?;
    }
    lease(dir, &config.app, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readers_share_a_nonblocking_guard_with_native_settings_writers() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".turnraft");
        let a = lease(&dir, "opencode", false).unwrap();
        let b = lease(&dir, "opencode", false).unwrap();
        let mut config = Config {
            layers: vec![],
            app: "opencode".to_string(),
            path: home.path().join("opencode.json"),
            storage: dir.join("opencode.json"),
        };
        assert!(write_guard(&config).is_err());
        let other = lease(&dir, "claude", true).unwrap();
        assert!(lease(&dir, "claude", false).is_err());
        drop(other);
        drop(a);
        config.storage = dir.join("files/project.json");
        assert!(write_guard(&config).is_err());
        drop(b);
        let exclusive = write_guard(&config).unwrap();
        assert!(lease(&dir, "opencode", false).is_err());
        drop(exclusive);
        assert!(lease(&dir, "opencode", false).is_ok());
    }
}
