//! The Terminal command contains no arbitrary shell fragments. Build it from
//! a freshly checked native command and quote each value in AppleScript.
use super::{desktop::osa, work};
use std::{ffi::OsStr, path::Path, process::Command};
use tauri::WebviewWindow;
use turnraft::{Library, ResumeReview};

#[tauri::command]
pub async fn review_resume(
    window: WebviewWindow,
    key: String,
    profile: Option<String>,
) -> Result<ResumeReview, String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    work(move || {
        Library::local()
            .and_then(|lib| lib.review_resume_with_profile(&key, profile.as_deref()))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn resume_session(
    window: WebviewWindow,
    key: String,
    token: String,
    profile: Option<String>,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    work(move || {
        let command = Library::local()
            .and_then(|lib| lib.resume_with_profile(&key, &token, profile.as_deref()))
            .map_err(|e| e.to_string())?;
        let args = terminal_args(&command)?;
        let script = format!(
            "{BUILD}\ntell application \"Terminal\"\nactivate\ndo script cmd\nend tell\nend run"
        );
        osa(
            &script,
            &args.iter().map(String::as_str).collect::<Vec<_>>(),
        )
        .map_err(|_| "Could not open Terminal".into())
    })
    .await
}

// Preserve the Terminal user's normal tools after the selected launcher
// directory. In particular, an npm shim may need its sibling node executable.
const BUILD: &str = r#"on run argv
set cmd to "cd -- " & quoted form of (item 1 of argv) & " && /usr/bin/env"
repeat with n from 3 to count of argv
    if n = (item 2 of argv as integer) then
        set cmd to cmd & " PATH=" & quoted form of (item n of argv) & ":\"$PATH\""
    else
        set cmd to cmd & " " & quoted form of (item n of argv)
    end if
end repeat"#;

fn terminal_args(command: &Command) -> Result<Vec<String>, String> {
    let text = |v: &OsStr| {
        v.to_str()
            .filter(|s| !s.chars().any(char::is_control))
            .map(str::to_owned)
            .ok_or("Invalid terminal path")
    };
    let bin = Path::new(command.get_program());
    let project = command.get_current_dir().ok_or("Project unavailable")?;
    let mut args = vec![text(project.as_os_str())?, String::new()];
    let mut assignments = Vec::new();
    for (key, value) in command.get_envs() {
        match (text(key)?.as_str(), value) {
            ("PATH", _) => (),
            (
                key @ ("CODEX_HOME" | "CLAUDE_CONFIG_DIR" | "QODER_CONFIG_DIR" | "XDG_DATA_HOME"),
                Some(value),
            ) => assignments.push(format!("{key}={}", text(value)?)),
            (key @ ("OPENCODE_DB" | "OPENCODE_DATABASE" | "OPENCODE_SERVER_URL"), None) => {
                args.extend(["-u".into(), key.into()])
            }
            _ => return Err("Unexpected terminal environment".into()),
        }
    }
    if assignments.len() != 1 {
        return Err("Missing session location".into());
    }
    args[1] = (args.len() + 1).to_string();
    args.push(text(bin.parent().ok_or("Missing program")?.as_os_str())?);
    args.extend(assignments);
    args.push(text(bin.as_os_str())?);
    for arg in command.get_args() {
        args.push(text(arg)?);
    }
    Ok(args)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn terminal_preserves_literal_paths_and_removes_opencode_overrides() {
        // Exercise the exact AppleScript formatter without sending any Apple
        // Events to the user's Terminal. The client here only echoes arguments.
        let sample = "/tmp/书 库's $(echo wrong) $HOME; *";
        let mut command = Command::new("/bin/sh");
        command.current_dir("/private/tmp")
            .env("XDG_DATA_HOME",sample)
            .env_remove("OPENCODE_DB")
            .env_remove("OPENCODE_DATABASE")
            .env_remove("OPENCODE_SERVER_URL")
            .env("PATH","/private/builder")
            .args(["-c",r#"printf "%s\n" "$PWD" "$XDG_DATA_HOME" "$PATH" "$OPENCODE_DB$OPENCODE_DATABASE$OPENCODE_SERVER_URL" "$1""#,"client",sample]);
        let formatted = Command::new("/usr/bin/osascript")
            .args(["-e", &format!("{BUILD}\nreturn cmd\nend run")])
            .args(terminal_args(&command).unwrap())
            .output()
            .unwrap();
        assert!(
            formatted.status.success(),
            "{}",
            String::from_utf8_lossy(&formatted.stderr)
        );
        let line = String::from_utf8(formatted.stdout).unwrap();
        assert!(!line.contains("builder"));
        let result = Command::new("/bin/zsh")
            .env_clear()
            .env("PATH", "/usr/bin")
            .env("OPENCODE_DB", "other")
            .env("OPENCODE_DATABASE", "other")
            .env("OPENCODE_SERVER_URL", "other")
            .args(["-fc", &line])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            String::from_utf8(result.stdout).unwrap(),
            format!("/private/tmp\n{sample}\n/bin:/usr/bin\n\n{sample}\n")
        );
        command.env("EXTRA_KEY", "private");
        assert!(terminal_args(&command).is_err());
    }
}
