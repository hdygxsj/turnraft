//! Metadata only. Never invoke an agent or open a session database (even a
//! read-only SQLite connection can create sidecars). Keep paths out of reports.
use crate::{teams, Library, ADAPTERS, STORES};
use serde::Serialize;
use std::{env, fmt, io, path::Path};

#[derive(Serialize)]
pub struct Diagnostics {
    version: &'static str,
    os: &'static str,
    arch: &'static str,
    codex_chat: &'static str,
    custom_codex_home: bool,
    agents: Vec<Agent>,
}

#[derive(Serialize)]
struct Agent {
    agent: &'static str,
    storage: &'static str,
    // Only names selected from the built-in allowlist, never environment values.
    #[serde(skip_serializing_if = "Option::is_none")]
    storage_env: Option<&'static str>,
    cli: Option<bool>,
}

pub(crate) fn inspect(path: &Path, directory: bool) -> &'static str {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => "missing",
        Err(_) => "inaccessible",
        Ok(m) if m.is_symlink() => "symlink",
        Ok(m) if (directory && m.is_dir()) || (!directory && m.is_file()) => "present",
        Ok(_) => "wrong_type",
    }
}

impl Library {
    pub fn diagnostics(&self) -> Diagnostics {
        let mut agents = Vec::new();
        let mut record = |agent, storage| {
            agents.push(Agent {
                agent,
                storage,
                storage_env: self.overrides.get(agent).copied(),
                cli: teams::cli_available(agent),
            })
        };
        for adapter in ADAPTERS {
            if self.relative_root(adapter.name()) {
                record(adapter.name(), "relative");
            } else if let Some(home) = self.homes.get(adapter.name()) {
                record(adapter.name(), inspect(&home.join(adapter.root()), true));
            }
        }
        for store in STORES {
            if self.relative_root(store.name()) {
                record(store.name(), "relative");
            } else if let Some(home) = self.homes.get(store.name()) {
                let dir = store.session_directory(home);
                record(
                    store.name(),
                    inspect(dir.as_deref().unwrap_or(home), dir.is_some()),
                );
            }
        }
        Diagnostics {
            version: env!("CARGO_PKG_VERSION"),
            os: env::consts::OS,
            arch: env::consts::ARCH,
            codex_chat: if teams::native_chat_default() {
                "app-server"
            } else {
                "exec"
            },
            custom_codex_home: self.relative_root("codex")
                || self.homes.get("codex").is_some_and(|path| {
                    dirs::home_dir().is_some_and(|home| *path != home.join(".codex"))
                }),
            agents,
        }
    }
}

impl fmt::Display for Diagnostics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let relative_codex = self
            .agents
            .iter()
            .any(|a| a.agent == "codex" && a.storage == "relative");
        writeln!(f, "Turnraft {}  {} / {}", self.version, self.os, self.arch)?;
        writeln!(
            f,
            "New Codex chats: {}  CODEX_HOME: {}",
            self.codex_chat,
            if relative_codex {
                "relative (skipped)"
            } else if self.custom_codex_home {
                "custom"
            } else {
                "default"
            }
        )?;
        writeln!(
            f,
            "{:<14} {:<16} {:<10} Storage override",
            "Agent", "Session storage", "Team CLI"
        )?;
        for a in &self.agents {
            let cli = match a.cli {
                None => "n/a",
                Some(true) => "found",
                Some(false) => "missing",
            };
            writeln!(
                f,
                "{:<14} {:<16} {cli:<10} {}",
                a.agent,
                a.storage,
                a.storage_env.unwrap_or("-")
            )?;
        }
        writeln!(
            f,
            "Metadata only. No sessions opened, agents launched or logins tested."
        )?;
        if self.agents.iter().any(|a| a.storage == "relative") {
            writeln!(f, "Relative storage paths were skipped. Set the indicated variables to absolute paths and restart Turnraft.")?;
        }
        if self.custom_codex_home && !relative_codex {
            writeln!(f, "Check that Turnraft and Codex use the same CODEX_HOME.")?;
        }
        if self
            .agents
            .iter()
            .any(|a| matches!(a.storage, "symlink" | "wrong_type" | "inaccessible"))
        {
            writeln!(
                f,
                "Check the storage type and permissions. Symlinked session roots are skipped."
            )?;
        }
        Ok(())
    }
}
