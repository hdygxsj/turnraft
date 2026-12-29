//! The Terminal command contains no arbitrary shell fragments. Build it from
//! a freshly checked native command and quote each value in AppleScript.
use super::{desktop::osa, work};
use std::{ffi::OsStr, path::Path, process::Command};
use tauri::WebviewWindow;
use turnraft::{Library, ResumeReview};

// This is deliberately separate from the path-free diagnostics report.
// Never execute a command, search PATH or take a location from the webview.
#[tauri::command]
pub fn bundled_cli_demo(window: WebviewWindow, chinese: bool) -> Option<String> {
    if window.label() != "main" {
        return None;
    }
    #[cfg(target_os = "macos")]
    return demo_command(&std::env::current_exe().ok()?, chinese);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = chinese;
        None
    }
}

// Only a verified helper path is exposed. The UI supplies fixed examples,
// never interpolates the name or content of an incoming notification.
#[tauri::command]
pub fn bundled_notify_cli(window: WebviewWindow) -> Option<String> {
    if window.label() != "main" {
        return None;
    }
    #[cfg(target_os = "macos")]
    return quoted_helper(&std::env::current_exe().ok()?);
    #[cfg(not(target_os = "macos"))]
    None
}

#[cfg(target_os = "macos")]
fn demo_command(exe: &Path, chinese: bool) -> Option<String> {
    let language = if chinese { "zh" } else { "en" };
    Some(format!(
        "{} demo --language {language}",
        quoted_helper(exe)?
    ))
}

#[cfg(target_os = "macos")]
fn quoted_helper(exe: &Path) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    if !exe.is_absolute() || !exe.ends_with("Contents/MacOS/turnraft-desktop") {
        return None;
    }
    let contents = exe.parent()?.parent()?;
    if contents.parent()?.extension()? != "app" {
        return None;
    }
    let cli = contents.join("Helpers/turnraft");
    let metadata = cli.symlink_metadata().ok()?;
    if !metadata.is_file()
        || metadata.permissions().mode() & 0o111 == 0
        || cli.canonicalize().ok()? != cli
    {
        return None;
    }
    let path = cli.to_str()?;
    if path.contains("/AppTranslocation/")
        || path.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    Some(format!("'{}'", path.replace('\'', "'\\''")))
}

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
    fn bundled_demo_uses_only_the_relocated_app_and_preserves_literal_paths() {
        use std::fs;
        use std::os::unix::fs::{symlink, PermissionsExt};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let app = root.join("书 库's $(echo wrong) $HOME; *.app");
        let exe = app.join("Contents/MacOS/turnraft-desktop");
        let helper = app.join("Contents/Helpers/turnraft");
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        assert!(demo_command(&exe, false).is_none());
        fs::write(&helper, "#!/bin/sh\nprintf '%s\\n' \"$0\" \"$@\"").unwrap();
        assert!(demo_command(&exe, false).is_none());
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
        for (chinese, lang) in [(true, "zh"), (false, "en")] {
            let line = demo_command(&exe, chinese).unwrap();
            let output = Command::new("/bin/zsh")
                .env_clear()
                .args(["-fc", &line])
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(
                String::from_utf8(output.stdout).unwrap(),
                format!("{}\ndemo\n--language\n{lang}\n", helper.display())
            );
        }
        assert!(demo_command(&root.join("turnraft-desktop"), false).is_none());
        let moved = root.join("two\nlines.app");
        fs::rename(&app, &moved).unwrap();
        assert!(demo_command(&moved.join("Contents/MacOS/turnraft-desktop"), true).is_none());
        fs::rename(&moved, &app).unwrap();
        fs::remove_file(&helper).unwrap();
        symlink("/bin/echo", &helper).unwrap();
        assert!(demo_command(&exe, false).is_none());
    }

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
