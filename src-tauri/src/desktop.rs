use super::work;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Manager, WebviewWindow};
use turnraft::{desk, Library};

#[tauri::command]
pub async fn desk_request(req: Value) -> Result<Value, String> {
    work(move || desk::run(req).map_err(|e| e.to_string())).await
}
#[derive(serde::Deserialize)]
pub struct ExportSelection {
    version: String,
    records: Vec<usize>,
}

fn export_request<'a>(
    key: &'a str,
    format: &'a str,
    mask: bool,
    added: Option<&'a str>,
    selection: Option<&'a ExportSelection>,
) -> desk::ExportRequest<'a> {
    desk::ExportRequest {
        key,
        format,
        mask,
        scope: match added {
            None => desk::ExportScope::Full,
            Some(v) => desk::ExportScope::Added { version: Some(v) },
        },
        hide: selection.map_or(&[], |s| s.records.as_slice()),
        source_version: selection.map(|s| s.version.as_str()),
    }
}

#[tauri::command]
pub async fn review_export(
    window: WebviewWindow,
    key: String,
    format: String,
    mask: bool,
    added_version: Option<String>,
    selection: Option<ExportSelection>,
) -> Result<desk::ExportReview, String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    work(move || {
        let req = export_request(
            &key,
            &format,
            mask,
            added_version.as_deref(),
            selection.as_ref(),
        );
        Library::local()
            .and_then(|lib| req.review(&lib))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn inspect_export(
    window: WebviewWindow,
    key: String,
    format: String,
    token: String,
    added_version: Option<String>,
    selection: Option<ExportSelection>,
) -> Result<Vec<desk::ExportRecord>, String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    work(move || {
        let req = export_request(
            &key,
            &format,
            true,
            added_version.as_deref(),
            selection.as_ref(),
        );
        Library::local()
            .and_then(|lib| req.inspect(&lib, &token))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn export_session(
    window: WebviewWindow,
    key: String,
    format: String,
    mask: bool,
    token: String,
    added_version: Option<String>,
    selection: Option<ExportSelection>,
) -> Result<Option<PathBuf>, String> {
    if window.label() != "main" || !matches!(format.as_str(), "md" | "html" | "json") {
        return Err("unavailable".into());
    }
    work(move || {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Turnraft", &[&format])
            .set_file_name(if added_version.is_some() {
                format!("Turnraft-additions.{format}")
            } else {
                format!("Turnraft.{format}")
            })
            .save_file()
        else {
            return Ok(None);
        };
        let req = export_request(
            &key,
            &format,
            mask,
            added_version.as_deref(),
            selection.as_ref(),
        );
        Library::local()
            .and_then(|lib| req.save(&lib, &token, &path))
            .map_err(|e| e.to_string())?;
        Ok(Some(path))
    })
    .await
}
#[tauri::command]
pub async fn pick_skill() -> Result<Option<PathBuf>, String> {
    work(|| Ok(rfd::FileDialog::new().pick_folder())).await
}
#[tauri::command]
pub async fn resume_claude_member(
    window: WebviewWindow,
    run: String,
    call: usize,
    session: String,
    workspace: PathBuf,
    write: bool,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    work(move||{
        let args=turnraft::teams::claude_resume(&run,call,&session,&workspace,write)
            .map_err(|e|e.to_string())?;
        let script=r#"on run argv
set cmd to "cd -- " & quoted form of (item 1 of argv) & " && /usr/bin/env CLAUDE_CONFIG_DIR=" & quoted form of (item 2 of argv)
repeat with n from 3 to count of argv
    set cmd to cmd & " " & quoted form of (item n of argv)
end repeat
tell application "Terminal"
    activate
    do script cmd
end tell
end run"#;
        osa(script,&args.iter().map(String::as_str).collect::<Vec<_>>())
    }).await
}

pub(super) fn osa(script: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}
#[derive(Default)]
pub struct Resident(AtomicBool);

impl Resident {
    pub fn enabled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[tauri::command]
pub fn keep_running(window: WebviewWindow, enabled: bool) -> Result<(), String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    window
        .state::<Resident>()
        .0
        .store(enabled, Ordering::Relaxed);
    Ok(())
}

pub fn focus(app: &AppHandle, page: &str) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        if !page.is_empty() {
            let _ = win.eval(format!("window.trayPage({})", json!(page)));
        }
    }
}
#[tauri::command]
pub async fn desktop(
    app: AppHandle,
    window: WebviewWindow,
    action: String,
    text: Option<String>,
    spot: Option<(i32, i32)>,
) -> Result<Option<[f64; 2]>, String> {
    let text = text.unwrap_or_default();
    match action.as_str(){
        "focus"=>focus(&app,"inbox"),
        // The main window owns the actual conversation reference. Do not
        // focus it until the reader is ready (focus also marks the inbox read).
        "open-reply" if window.label()=="pet" && text.len()==32 &&
            text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))=>{
            let main=app.get_webview_window("main").ok_or("Main window unavailable")?;
            main.eval(format!("window.openPetReply?.({})",json!(text))).map_err(|e|e.to_string())?;
        }
        "reveal-reader" if window.label()=="main"=>focus(&app,""),
        "attributes" if window.label()=="pet"=>focus(&app,"pet-attributes"),
        "drag" if window.label()=="pet"=>{
            let next=if text=="floor" {"floor"} else {"stay"};
            super::stroll::mode(next);
            if let Some(main)=app.get_webview_window("main"){let _=main.eval(format!("window.petDetached?.({})",json!(next)));}
            return super::stroll::drag(&window,next=="floor").await;
        },
        "play-find" if window.label()=="main"=>{
            if let Some(pet)=app.get_webview_window("pet"){
                pet.eval(format!("window.takeOutFind?.({})",json!(text))).map_err(|e|e.to_string())?;
            }
        },
        "scout" if window.label()=="pet"=>{
            if let Some(main)=app.get_webview_window("main"){
                main.eval(format!("window.scoutPet?.({})",json!(text))).map_err(|e|e.to_string())?;
            }
        },
        "quick" if window.label()=="pet"=>{
            let handler=match text.as_str() {
                "free"|"floor"|"stay"=>"petModeRequest",
                "snack"|"meal"|"wash"|"play"=>"quickCare",
                _=>return Err("Unknown action".into())
            };
            if let Some(main)=app.get_webview_window("main"){
                main.eval(format!("window.{handler}?.({})",json!(text))).map_err(|e|e.to_string())?;
            }
        },
        "hide"=>{
            super::stroll::mode("hidden");
            if let Some(w)=app.get_webview_window("pet"){let _=w.eval("window.pausePet?.()");w.hide().map_err(|e|e.to_string())?;}
            if window.label()=="pet"{if let Some(w)=app.get_webview_window("main"){let _=w.eval("setPet(false)");}}
        }
        "show" if window.label()=="main"=>super::companions::present(&app,&window,match text.as_str(){"notch"|"badge"|"stay"|"floor"=>&text,_=>"free"},spot)?,
        "align" if window.label()=="main" && matches!(text.as_str(),"notch"|"badge")=>{
          if let Some(pet)=app.get_webview_window("pet"){
            super::companions::position(&app,&window,&pet,&text,true)?;
          }
        }
        "say"=>if let Some(w)=app.get_webview_window("pet"){w.eval(format!("window.speak?.({})",json!(text))).map_err(|e|e.to_string())?;},
        "notify"=>work(move||osa("on run argv\ndisplay notification (item 1 of argv) with title \"Turnraft\"\nend run",&[&text])).await?,
        "usage"=>if let Some(tray)=app.tray_by_id("turnraft"){tray.set_tooltip(Some(&text)).map_err(|e|e.to_string())?;},
        _=>return Err("Unknown desktop action".into())
    }
    Ok(None)
}
pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::TrayIconBuilder,
    };
    let menu = Menu::new(app)?;
    for (id, title) in [
        ("home", "Turnraft"),
        ("recent", "最近会话 / Recent"),
        ("api", "切换 API / API"),
        ("usage", "今日用量 / Today"),
        ("inbox", "消息 / Inbox"),
        ("pets", "定制桌宠 / Pet studio"),
        ("pet", "显示或隐藏桌宠 / Show or hide pet"),
        ("quit", "退出 / Quit"),
    ] {
        menu.append(&MenuItem::with_id(app, id, title, true, None::<&str>)?)?;
    }
    let mut builder = TrayIconBuilder::with_id("turnraft")
        .menu(&menu)
        .tooltip("Turnraft")
        .on_menu_event(|app, e| {
            let id = e.id().as_ref();
            if id == "quit" {
                app.exit(0)
            } else if id == "pet" {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.eval("window.trayPage(\"pet\")");
                }
            } else {
                focus(app, if id == "home" { "" } else { id })
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone())
    }
    builder.build(app)?;
    Ok(())
}

#[tauri::command]
pub async fn test_stdio(
    file: Option<String>,
    hash: String,
    app: String,
    name: String,
    project: Option<PathBuf>,
) -> Result<Value, String> {
    #[cfg(unix)]
    return work(move||turnraft::config::vault::test_selected_stdio(&app,&name,project.as_deref(),file.as_deref(),&hash,|prompt|{
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Warning)
        .set_title("运行本地 MCP 服务？ / Run local MCP server?")
        .set_description(format!("将执行以下命令，使用配置中的环境变量。仅运行你信任的程序。\nOnly run a trusted command. It will receive its configured environment.\n\n{prompt}"))
        .set_buttons(rfd::MessageButtons::YesNo).show()==rfd::MessageDialogResult::Yes
    }).map_err(|e|e.to_string())).await;
    #[cfg(not(unix))]
    Err("Unavailable".into())
}

#[tauri::command]
pub async fn export_plugin(
    name: String,
    release: String,
    archived: bool,
) -> Result<Option<PathBuf>, String> {
    work(move || {
        turnraft::skills::plugins::run(
            &json!({"action":"show","name":name,"release":release,"archived":archived}),
        )
        .map_err(|e| e.to_string())?;
        let Some(path) = rfd::FileDialog::new()
            .add_filter("ZIP", &["zip"])
            .set_file_name(format!("{name}-{release}.zip"))
            .save_file()
        else {
            return Ok(None);
        };
        turnraft::skills::plugins::export(&name, &release, archived, &path)
            .map_err(|e| e.to_string())?;
        Ok(Some(path))
    })
    .await
}
