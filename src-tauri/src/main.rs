#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::path::PathBuf;
use turnraft::{Catalog, Library, Outcome, Preview, ProjectItem, Receipt, Selection};

async fn work<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn diagnostics() -> Result<turnraft::Diagnostics, String> {
    work(|| {
        Library::local()
            .map(|lib| lib.diagnostics())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn sessions() -> Result<Catalog, String> {
    work(|| {
        Library::local()
            .map(|lib| lib.list())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn preview(key: String) -> Result<Preview, String> {
    work(move || {
        Library::local()
            .and_then(|lib| lib.preview(&key))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn inspect_image(
    window: tauri::WebviewWindow,
    key: String,
    version: String,
    number: usize,
    to: Option<String>,
) -> Result<turnraft::ImageReview, String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    work(move || {
        Library::local()
            .and_then(|lib| lib.inspect_image(&key, &version, number, to.as_deref(), true))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn copy_additions(
    window: tauri::WebviewWindow,
    key: String,
) -> Result<turnraft::CopyAdditions, String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    work(move || {
        Library::local()
            .and_then(|l| l.copy_additions(&key))
            .map_err(|_| "unavailable".to_owned())
    })
    .await
}

#[tauri::command]
async fn check_copies(
    window: tauri::WebviewWindow,
    keys: Vec<String>,
) -> Result<Vec<turnraft::CopyCheck>, String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    work(move || {
        Library::local()
            .and_then(|lib| lib.check_copies(&keys))
            .map_err(|_| "unavailable".to_owned())
    })
    .await
}

#[tauri::command]
async fn copy_review(
    key: String,
    to: String,
    version: String,
    excluded_images: Option<Vec<usize>>,
    hide_sensitive: Option<bool>,
) -> Result<turnraft::CopyReview, String> {
    work(move || {
        Library::local()
            .and_then(|lib| {
                lib.review_filtered(
                    &key,
                    &to,
                    &version,
                    excluded_images.as_deref().unwrap_or_default(),
                    hide_sensitive.unwrap_or_default(),
                )
            })
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn migrate(
    key: String,
    to: String,
    token: String,
    excluded_images: Option<Vec<usize>>,
    hide_sensitive: Option<bool>,
) -> Result<Receipt, String> {
    work(move || {
        Library::local()
            .and_then(|lib| {
                lib.copy_filtered(
                    &key,
                    &to,
                    &token,
                    excluded_images.as_deref().unwrap_or_default(),
                    hide_sensitive.unwrap_or_default(),
                )
            })
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn preview_project(project: PathBuf, keys: Vec<String>) -> Result<Vec<ProjectItem>, String> {
    work(move || {
        Library::local()
            .and_then(|lib| lib.preview_project(&project, &keys))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn review_project_repeats(
    project: PathBuf,
    to: String,
    items: Vec<Selection>,
) -> Result<std::collections::BTreeMap<String, turnraft::CopyReview>, String> {
    work(move || {
        Library::local()
            .and_then(|lib| lib.review_project_repeats(&project, &to, &items))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn migrate_project(
    project: PathBuf,
    to: String,
    items: Vec<Selection>,
    repeats: Option<std::collections::HashMap<String, String>>,
    excluded_images: Option<std::collections::HashMap<String, Vec<usize>>>,
    hide_sensitive: Option<std::collections::HashSet<String>>,
) -> Result<Vec<Outcome>, String> {
    work(move || {
        Library::local()
            .and_then(|lib| {
                lib.copy_project_filtered(
                    &project,
                    &to,
                    &items,
                    &repeats.unwrap_or_default(),
                    &excluded_images.unwrap_or_default(),
                    &hide_sensitive.unwrap_or_default(),
                )
            })
            .map_err(|e| e.to_string())
    })
    .await
}

use turnraft::config::{Config, Draft, Plan, Status};
#[tauri::command]
async fn usage() -> Result<turnraft::Usage, String> {
    work(|| {
        Library::local()
            .map(|lib| lib.usage())
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
async fn profiles(app: String) -> Result<Status, String> {
    work(move || {
        Config::local(app)
            .and_then(|c| c.status())
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
async fn save_profile(app: String, draft: Draft) -> Result<String, String> {
    work(move || {
        Config::local(app)
            .and_then(|c| c.save(draft))
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
async fn fetch_models(app: String, draft: Draft) -> Result<Vec<String>, String> {
    work(move || {
        Config::local(app)
            .and_then(|c| c.fetch_models(draft))
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
async fn reorder_profiles(app: String, ids: Vec<String>) -> Result<(), String> {
    work(move || {
        Config::local(app)
            .and_then(|c| c.reorder(ids))
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
async fn remove_profile(app: String, id: String) -> Result<(), String> {
    work(move || {
        Config::local(app)
            .and_then(|c| c.remove(id))
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
async fn change_profile(
    app: String,
    id: Option<String>,
    version: Option<String>,
) -> Result<Plan, String> {
    work(move || {
        Config::local(app)
            .and_then(|c| c.change(id, version))
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
async fn restore_api(app: String, version: Option<String>) -> Result<Plan, String> {
    work(move || {
        Config::local(app)
            .and_then(|c| c.restore_api(version))
            .map_err(|e| e.to_string())
    })
    .await
}
use turnraft::skills::{self, Operation, SkillKey, Skills};

#[tauri::command]
async fn skill_list(project: Option<PathBuf>) -> Result<skills::Catalog, String> {
    work(move || {
        Skills::scoped(project.as_deref())
            .map(|library| library.list())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn skill_preview(project: Option<PathBuf>, key: SkillKey) -> Result<skills::Preview, String> {
    work(move || {
        Skills::scoped(project.as_deref())
            .and_then(|library| library.preview(&key))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn skill_apply(
    project: Option<PathBuf>,
    key: SkillKey,
    operation: Operation,
    version: String,
) -> Result<PathBuf, String> {
    work(move || {
        Skills::scoped(project.as_deref())
            .and_then(|library| library.apply(&key, &operation, &version))
            .map_err(|e| e.to_string())
    })
    .await
}

mod companions;
mod desktop;
mod stroll;
fn main() {
    tauri::Builder::default()
        .setup(desktop::setup)
        .on_window_event(|window, event| {
            if let ("pet", tauri::WindowEvent::Moved(p)) = (window.label(), event) {
                use tauri::Manager;
                if let Some(main) = window.get_webview_window("main") {
                    stroll::remember(&main, *p);
                }
            }
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                use tauri::Manager;
                window.app_handle().exit(0);
            }
        })
        .invoke_handler(tauri::generate_handler![
            companions::pet_command,
            desktop::desktop,
            desktop::desk_request,
            desktop::test_stdio,
            desktop::review_export,
            desktop::export_session,
            desktop::resume_session,
            desktop::resume_claude_member,
            desktop::pick_skill,
            desktop::export_plugin,
            skill_list,
            skill_preview,
            skill_apply,
            diagnostics,
            sessions,
            preview,
            inspect_image,
            copy_additions,
            check_copies,
            copy_review,
            migrate,
            preview_project,
            review_project_repeats,
            migrate_project,
            usage,
            profiles,
            save_profile,
            fetch_models,
            reorder_profiles,
            remove_profile,
            change_profile,
            restore_api
        ])
        .build(tauri::generate_context!())
        .expect("Failed to start Turnraft")
        .run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                turnraft::teams::shutdown();
            }
        });
}
