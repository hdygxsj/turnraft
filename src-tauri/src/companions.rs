use super::{desktop::osa, work};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use turnraft::pets;
static ICON_GENERATION: AtomicU64 = AtomicU64::new(0);

// Animate an event briefly. Never keep a polling loop alive for an idle icon.
fn update_icon(app: &AppHandle, req: &Value, id: &str) -> Result<(), String> {
    let epoch = ICON_GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    let tray = app.tray_by_id("turnraft").ok_or("Menu bar unavailable")?;
    if id.is_empty() {
        return tray
            .set_icon(app.default_window_icon().cloned())
            .map_err(|e| e.to_string());
    }
    let pack = pets::by_id(id).map_err(|e| e.to_string())?;
    let state = req["state"].as_str().unwrap_or("idle");
    let unread = req["unread"] == true;
    let frame = |n| tauri::image::Image::new_owned(pack.icon(state, unread, n), 44, 44);
    tray.set_icon(Some(frame(0))).map_err(|e| e.to_string())?;
    if let Some(strip) = pack
        .meta
        .states
        .get(state)
        .filter(|s| s.frames > 1 && state != "idle" && req["motion"] == true)
    {
        let interval = std::time::Duration::from_millis(1000 / u64::from(strip.fps.min(8)));
        let frames: Vec<_> = (0..strip.frames).map(frame).collect();
        std::thread::spawn(move || {
            for image in frames
                .iter()
                .cycle()
                .skip(1)
                .take((frames.len() * 2).min(20))
            {
                std::thread::sleep(interval);
                if ICON_GENERATION.load(Ordering::Relaxed) != epoch
                    || tray.set_icon(Some(image.clone())).is_err()
                {
                    break;
                }
            }
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn pet_command(window: WebviewWindow, req: Value) -> Result<Value, String> {
    if req["op"] == "load" {
        return work(move || {
            pets::by_id(req["id"].as_str().unwrap_or_default())
                .map(|pack| pack.payload())
                .map_err(|e| e.to_string())
        })
        .await;
    }
    if window.label() == "pet" {
        use super::stroll::{motion, Motion};
        match req["op"].as_str() {
            Some("halt") => {
                super::stroll::stop();
                return Ok(Value::Null);
            }
            Some("settle") => {
                return motion(
                    window,
                    Motion::Settle {
                        instant: req["instant"] == true,
                        released: req["released"] == true,
                        velocity: [0, 1].map(|i| req["velocity"][i].as_f64().unwrap_or_default()),
                    },
                )
                .await
            }
            Some("jump") => return motion(window, Motion::Jump(req["instant"] == true)).await,
            Some("walk") => {
                let dx = req["dx"].as_f64().ok_or("Missing distance")?;
                let dy = req["dy"].as_f64().ok_or("Missing distance")?;
                let bonus = req["speedBonus"].as_u64().unwrap_or(0).min(30);
                return motion(window, Motion::Walk(dx, dy, bonus)).await;
            }
            _ => {}
        }
    }
    if window.label() != "main" {
        return Err("Main window only".into());
    }
    let app = window.app_handle().clone();
    work(move||{
        let id=req["id"].as_str().unwrap_or_default();
        match req["op"].as_str(){
            Some("list")=>pets::catalog().map_err(|e|e.to_string()),
            Some("import"|"image")=>{
                let dialog=rfd::FileDialog::new();
                let file=if req["op"]=="image"{dialog.add_filter("PNG / WebP",&["png","webp"]).pick_file()}else{dialog.pick_folder()};
                let Some(file)=file else{return Ok(Value::Null)};
                Ok(json!(pets::import(&file).map_err(|e|e.to_string())?))
            }
            Some("kit")=>{
                let Some(folder)=rfd::FileDialog::new().pick_folder() else{return Ok(Value::Null)};
                let path=folder.join("turnraft-pet");
                pets::kit(&path).map_err(|e|e.to_string())?;
                Ok(json!(path))
            }
            Some("gameplay")=>{
                let pack=match req["source"].as_str(){
                    Some("example")=>pets::gameplay::parse(pets::gameplay::EXAMPLE),
                    Some("workspace")=>pets::gameplay::output(id),
                    Some("file")=>{
                        let Some(path)=rfd::FileDialog::new().add_filter("gameplay.json",&["json"]).pick_file() else{return Ok(Value::Null)};
                        pets::gameplay::load(&path)
                    }
                    _=>return Err("Invalid gameplay source".into())
                }.map_err(|e|e.to_string())?;
                Ok(json!(pack))
            }
            Some("studio")=>{
                let agent=req["agent"].as_str().unwrap_or_default();
                let command=match agent{
                    "codex"=>"codex", "claude"=>"claude", "opencode"=>"opencode --prompt",
                    "folder"=>"", _=>return Err("Unknown agent".into())
                };
                let game=req["gameplay"]==true;
                let reference=if !game && req["reference"]==true{
                    let Some(path)=rfd::FileDialog::new().add_filter("PNG / WebP",&["png","webp"]).pick_file() else{return Ok(Value::Null)};
                    Some(path)
                }else{None};
                let brief=req["brief"].as_str().unwrap_or_default();
                let path=if game{pets::gameplay_studio(brief,req.get("original").filter(|v|!v.is_null()))}else{pets::studio(brief,reference.as_deref())}.map_err(|e|e.to_string())?;
                let prompt=if game{"Read REQUEST.md and turnraft-pet/GAMEPLAY.md. Create and validate only output/gameplay.json in this workspace."}else{"Read REQUEST.md and turnraft-pet/SKILL.md in this directory. Make the requested Turnraft pet inside output/ and verify every state."};
                // No user prompt or filename becomes shell syntax. Run interactively,
                // preserving the CLI's permissions and normal approval prompts.
                let error=if !command.is_empty(){
                    let script="on run argv\n tell application \"Terminal\"\n activate\n do script \"cd -- \" & quoted form of (item 1 of argv) & \" && \" & (item 2 of argv) & \" \" & quoted form of (item 3 of argv)\n end tell\nend run";
                    osa(script,&[path.to_str().ok_or("Invalid path")?,command,prompt]).err()
                }else{None};
                Ok(json!({"id":format!("studio:{}",path.file_name().unwrap().to_string_lossy()),"path":path,"prompt":prompt,"error":error}))
            }
            Some("tray")=>{update_icon(&app,&req,id)?;Ok(Value::Null)}
            _=>Err("Unknown pet operation".into())
        }
    }).await
}

fn anchor(
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    mode: &str,
    tray: Option<f64>,
) -> (f64, f64) {
    let right = left + width;
    let x = match mode {
        "notch" => left + width / 2. + 32.,
        "badge" => tray.unwrap_or(right - 112.) - 90.,
        _ => right - 205.,
    };
    let y = if mode == "free" {
        (top + height - 192.).max(top)
    } else {
        top
    };
    (x.clamp(left, (right - 180.).max(left)), y)
}

pub fn present(
    app: &AppHandle,
    main: &WebviewWindow,
    mode: &str,
    spot: Option<(i32, i32)>,
) -> Result<(), String> {
    super::stroll::mode(mode);
    let existing = app.get_webview_window("pet");
    let was_visible = existing
        .as_ref()
        .is_some_and(|p| p.is_visible().unwrap_or(false));
    let pet = if let Some(w) = existing {
        w
    } else {
        WebviewWindowBuilder::new(app, "pet", WebviewUrl::App("pet.html".into()))
            .title("Turnraft")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .inner_size(180., 162.)
            .skip_taskbar(true)
            .always_on_top(true)
            .focused(false)
            .visible(false)
            .build()
            .map_err(|e| e.to_string())?
    };
    let _ = pet.set_visible_on_all_workspaces(true);
    if mode == "floor" {
        super::stroll::ground(&pet, main, was_visible)?;
    } else if mode == "stay" {
        if !was_visible
            && !spot
                .map(|p| super::stroll::restore(&pet, p))
                .transpose()?
                .unwrap_or(false)
        {
            position(app, main, &pet, "free", false)?;
        }
        if let Ok(pos) = pet.outer_position() {
            super::stroll::remember(main, pos)
        }
    } else {
        position(app, main, &pet, mode, was_visible)?;
    }
    pet.show().map_err(|e| e.to_string())?;
    pet.eval("window.refreshPet?.()").map_err(|e| e.to_string())
}

pub fn position(
    app: &AppHandle,
    main: &WebviewWindow,
    pet: &WebviewWindow,
    mode: &str,
    was_visible: bool,
) -> Result<(), String> {
    if let Ok(Some(m)) = main.current_monitor() {
        let scale = m.scale_factor();
        let s = m.work_area().size.to_logical::<f64>(scale);
        let p = m.work_area().position.to_logical::<f64>(scale);
        let tray = app
            .tray_by_id("turnraft")
            .and_then(|t| t.rect().ok().flatten())
            .and_then(|rect| {
                let center = rect.position.to_logical::<f64>(scale).x
                    + rect.size.to_logical::<f64>(scale).width / 2.;
                (center >= p.x && center < p.x + s.width).then_some(center)
            });
        let (x, y) = anchor(p.x, p.y, s.width, s.height, mode, tray);
        let desired = tauri::LogicalPosition::new(x, y).to_physical::<i32>(scale);
        if (mode != "free" || !was_visible) && pet.outer_position().ok() != Some(desired) {
            pet.set_position(tauri::LogicalPosition::new(x, y))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anchor_uses_logical_work_area() {
        assert_eq!(
            anchor(0., 32., 1440., 848., "badge", Some(1200.)),
            (1110., 32.)
        );
        assert_eq!(
            anchor(-1440., -600., 1440., 860., "notch", None),
            (-688., -600.)
        );
        assert_eq!(
            anchor(40., 24., 1280., 720., "badge", Some(1299.)),
            (1140., 24.)
        );
        assert_eq!(anchor(0., 0., 1280., 800., "free", None), (1075., 608.));
    }
}
