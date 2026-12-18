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
async fn migrate(key: String, to: String, version: String) -> Result<Receipt, String> {
    work(move || {
        Library::local()
            .and_then(|lib| lib.migrate(&key, &to, &version))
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
async fn migrate_project(
    project: PathBuf,
    to: String,
    items: Vec<Selection>,
) -> Result<Vec<Outcome>, String> {
    work(move || {
        Library::local()
            .and_then(|lib| lib.migrate_project(&project, &to, &items))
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
fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            sessions,
            preview,
            migrate,
            preview_project,
            migrate_project,
            usage,
            profiles,
            save_profile,
            fetch_models,
            reorder_profiles,
            remove_profile,
            change_profile
        ])
        .run(tauri::generate_context!())
        .expect("Failed to start Turnraft");
}
