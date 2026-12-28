//! A project copy owns its slot until the blocking worker has returned.
//! Never hold the slot lock across filesystem work or a webview call.
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{ipc::Channel, AppHandle, Manager, WebviewWindow};
use turnraft::{Library, Outcome, ProjectCopy, ProjectProgress, Selection};

#[derive(Default, Clone)]
pub struct Queue(Arc<Mutex<Slot>>);

#[derive(Default)]
struct Slot {
    serial: u64,
    active: bool,
    stopping: bool,
}

struct Job {
    queue: Queue,
    id: u64,
    last: Option<Instant>,
}

impl Queue {
    fn begin(&self) -> Result<Job, String> {
        let mut slot = self.0.lock().map_err(|_| "Copy queue unavailable")?;
        if slot.active {
            return Err("A project copy is already running".into());
        }
        slot.serial += 1;
        slot.active = true;
        slot.stopping = false;
        Ok(Job {
            queue: self.clone(),
            id: slot.serial,
            last: None,
        })
    }

    fn stop(&self, id: u64) -> bool {
        let Ok(mut slot) = self.0.lock() else {
            return false;
        };
        if !slot.active || slot.serial != id {
            return false;
        }
        slot.stopping = true;
        true
    }

    fn active(&self) -> bool {
        self.0.lock().is_ok_and(|slot| slot.active)
    }
}

impl Job {
    fn update(&mut self, progress: &Channel<Update>, counts: ProjectProgress) -> bool {
        // Throttle only rendering. Check for a stop between every pair of writes.
        if counts.processed() == counts.total
            || self
                .last
                .is_none_or(|at| at.elapsed() >= Duration::from_millis(60))
        {
            if progress
                .send(Update {
                    job: self.id,
                    counts,
                })
                .is_err()
            {
                return false;
            }
            self.last = Some(Instant::now());
        }
        self.proceed()
    }

    fn proceed(&self) -> bool {
        self.queue
            .0
            .lock()
            .is_ok_and(|slot| !slot.stopping && slot.serial == self.id)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.queue.0.lock() {
            slot.active = false;
        }
    }
}

pub fn show_active(app: &AppHandle) -> bool {
    if !app.state::<Queue>().active() {
        return false;
    }
    let Some(win) = app.get_webview_window("main") else {
        return false;
    };
    let _ = win.show();
    let _ = win.unminimize();
    let _ = win.set_focus();
    let _ = win.eval("window.batchCloseRequested?.()");
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    project: PathBuf,
    to: String,
    items: Vec<Selection>,
    repeats: HashMap<String, String>,
    excluded_images: HashMap<String, Vec<usize>>,
    hide_sensitive: HashSet<String>,
}

#[derive(Serialize)]
pub struct Update {
    job: u64,
    #[serde(flatten)]
    counts: ProjectProgress,
}

#[tauri::command]
pub async fn migrate_project(
    window: WebviewWindow,
    request: Request,
    progress: Channel<Update>,
) -> Result<Vec<Outcome>, String> {
    if window.label() != "main" {
        return Err("unavailable".into());
    }
    let mut job = window.state::<Queue>().begin()?;
    super::work(move || {
        let batch = ProjectCopy {
            project: &request.project,
            to: &request.to,
            items: &request.items,
            repeats: &request.repeats,
            excluded: &request.excluded_images,
            hidden: &request.hide_sensitive,
        };
        Library::local()
            .and_then(|lib| {
                lib.copy_project_controlled(batch, |counts| job.update(&progress, counts))
            })
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub fn stop_project_copy(window: WebviewWindow, job: u64) -> bool {
    window.label() == "main" && window.state::<Queue>().stop(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_channel_only_reports_counts_and_stop_is_checked_even_between_updates() {
        use tauri::ipc::InvokeResponseBody;
        let queue = Queue::default();
        let mut job = queue.begin().unwrap();
        let (send, recv) = std::sync::mpsc::channel();
        let channel = Channel::<Update>::new(move |body| {
            let InvokeResponseBody::Json(data) = body else {
                panic!("Expected JSON")
            };
            send.send(serde_json::from_str::<serde_json::Value>(&data).unwrap())
                .unwrap();
            Ok(())
        });
        let mut progress = ProjectProgress {
            total: 2,
            ..Default::default()
        };
        assert!(job.update(&channel, progress));
        assert_eq!(
            recv.try_recv().unwrap(),
            serde_json::json!({"job":job.id,"total":2,"created":0,"previous":0,"failed":0})
        );
        progress.created = 1;
        assert!(queue.stop(job.id));
        assert!(!job.update(&channel, progress));
        drop(job);
        let mut next = queue.begin().unwrap();
        assert!(next.update(&channel, progress));
        progress.failed += 1;
        assert!(next.update(&channel, progress));
        let terminal = recv.try_iter().last().unwrap();
        assert_eq!(
            terminal,
            serde_json::json!({"job":next.id,"total":2,"created":1,"previous":0,"failed":1})
        );
    }

    #[test]
    fn stop_is_bound_to_the_current_worker_until_it_returns() {
        let queue = Queue::default();
        let first = queue.begin().unwrap();
        assert!(queue.active());
        let id = first.id;
        assert!(queue.begin().is_err());
        assert!(first.proceed());
        let worker = queue.clone();
        std::thread::spawn(move || assert!(worker.stop(id)))
            .join()
            .unwrap();
        assert!(!first.proceed());
        assert!(queue.stop(id));
        assert!(queue.begin().is_err());
        drop(first);
        assert!(!queue.active() && !queue.stop(id));
        let next = queue.begin().unwrap();
        assert!(!queue.stop(id));
        assert!(next.proceed());
    }
}
