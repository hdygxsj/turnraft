//! Only decoded artwork and a validated frame map cross into the pet window.
pub mod gameplay;
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{
    imageops::FilterType, DynamicImage, GenericImageView, ImageFormat, ImageReader, Limits,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};
use uuid::Uuid;
const MAX: u64 = 20 * 1024 * 1024;
const EXAMPLE: &str = include_str!("../skills/turnraft-pet/assets/example/pet.json");
const BIRD: &[u8] = include_bytes!("../skills/turnraft-pet/assets/example/spritesheet.png");
pub const INSTRUCTIONS: &str = include_str!("../skills/turnraft-pet/SKILL.md");
const KIT: [(&str, &[u8]); 7] = [
    (
        "GAMEPLAY.md",
        include_bytes!("../skills/turnraft-pet/GAMEPLAY.md"),
    ),
    ("assets/gameplay.json", gameplay::EXAMPLE),
    ("SKILL.md", INSTRUCTIONS.as_bytes()),
    (
        "agents/openai.yaml",
        include_bytes!("../skills/turnraft-pet/agents/openai.yaml"),
    ),
    (
        "scripts/draw.mjs",
        include_bytes!("../skills/turnraft-pet/scripts/draw.mjs"),
    ),
    ("assets/example/pet.json", EXAMPLE.as_bytes()),
    ("assets/example/spritesheet.png", BIRD),
];
#[derive(Clone, Deserialize, Serialize, Debug)]
pub struct Strip {
    pub row: u32,
    pub frames: u32,
    pub fps: u32,
}
#[derive(Deserialize, Default, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Manifest {
    pub display_name: String,
    pub spritesheet_path: String,
    pub columns: u32,
    pub rows: u32,
    pub states: BTreeMap<String, Strip>,
}
pub struct Pack {
    pub meta: Manifest,
    pub bytes: Vec<u8>,
    image: DynamicImage,
    ext: &'static str,
}
fn component(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty()
            && !id.starts_with('.')
            && !id.contains(['/', '\\', ':'])
            && !id.chars().any(char::is_control),
        "Invalid package filename"
    );
    Ok(())
}
fn directory(p: &Path) -> Result<()> {
    ensure!(
        p.symlink_metadata()?.is_dir(),
        "Expected a directory, not a link"
    );
    Ok(())
}
fn read(p: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = p
        .symlink_metadata()
        .with_context(|| format!("Missing {}", p.display()))?;
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "Expected a regular file within the size limit"
    );
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut data = Vec::new();
    opts.open(p)?.take(limit + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= limit, "File too large");
    Ok(data)
}
fn decode(bytes: &[u8]) -> Result<(DynamicImage, &'static str)> {
    ensure!(bytes.len() as u64 <= MAX, "Max 20 MiB");
    let format = image::guess_format(bytes)?;
    let ext = match format {
        ImageFormat::Png => "png",
        ImageFormat::WebP => "webp",
        _ => bail!("Only PNG and WebP are supported"),
    };
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limit = Limits::default();
    limit.max_image_width = Some(4096);
    limit.max_image_height = Some(4096);
    limit.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limit);
    Ok((reader.decode()?, ext))
}
impl Pack {
    fn parse(mut meta: Manifest, bytes: Vec<u8>) -> Result<Self> {
        let (image, ext) = decode(&bytes)?;
        let (w, h) = image.dimensions();
        ensure!(
            !meta.display_name.trim().is_empty()
                && meta.display_name.chars().count() <= 80
                && !meta.display_name.chars().any(char::is_control),
            "Invalid displayName"
        );
        if meta.columns == 0 && meta.rows == 0 && meta.states.is_empty() {
            if w == 1536 && matches!(h, 1872 | 2288) {
                meta.columns = 8;
                meta.rows = h / 208;
                for (name, row, frames, fps) in [
                    ("idle", 0, 6, 5),
                    ("work", 7, 6, 7),
                    ("success", 4, 5, 6),
                    ("error", 5, 8, 6),
                    ("reply", 3, 4, 5),
                    ("pet", 3, 4, 5),
                ] {
                    meta.states.insert(name.into(), Strip { row, frames, fps });
                }
            } else {
                meta.columns = 1;
                meta.rows = 1;
                meta.states.insert(
                    "idle".into(),
                    Strip {
                        row: 0,
                        frames: 1,
                        fps: 1,
                    },
                );
            }
        }
        let (cols, rows) = (meta.columns, meta.rows);
        ensure!(
            (1..=32).contains(&cols)
                && (1..=32).contains(&rows)
                && w.is_multiple_of(cols)
                && h.is_multiple_of(rows),
            "Invalid sprite grid"
        );
        ensure!(
            meta.states.contains_key("idle") && meta.states.len() <= 24,
            "Missing idle or too many states"
        );
        // Older imports of Codex atlases already have explicit state maps.
        // Recover the native walking rows only when all eight cells are populated.
        if (w, cols) == (1536, 8)
            && matches!((h, rows), (1872, 9) | (2288, 11))
            && meta.states.get("work").is_some_and(|s| s.row == 7)
            && !meta.states.contains_key("walk")
        {
            for (name, row) in [("walk", 1), ("walkLeft", 2)] {
                if (0..8).all(|col| {
                    image
                        .view(col * 192, row * 208, 192, 208)
                        .pixels()
                        .any(|(_, _, p)| p[3] > 0)
                }) {
                    meta.states.entry(name.into()).or_insert(Strip {
                        row,
                        frames: 8,
                        fps: 10,
                    });
                }
            }
        }
        for (name, strip) in &meta.states {
            ensure!(
                matches!(
                    name.as_str(),
                    "idle"
                        | "work"
                        | "success"
                        | "error"
                        | "reply"
                        | "pet"
                        | "hang"
                        | "climb"
                        | "eat"
                        | "wash"
                        | "walk"
                        | "walkLeft"
                ) && strip.row < rows
                    && (1..=cols).contains(&strip.frames)
                    && (1..=24).contains(&strip.fps),
                "Invalid state {name}"
            );
            for col in 0..strip.frames {
                let cell = image.view(col * (w / cols), strip.row * (h / rows), w / cols, h / rows);
                ensure!(
                    cell.pixels().any(|(_, _, p)| p[3] > 0),
                    "Empty frame {name}/{col}"
                );
            }
        }
        meta.spritesheet_path = format!("spritesheet.{ext}");
        Ok(Self {
            meta,
            bytes,
            image,
            ext,
        })
    }
    pub fn load(path: &Path) -> Result<Self> {
        if path.is_file() && path.file_name().is_some_and(|n| n != "pet.json") {
            let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("Pet");
            return Self::parse(
                Manifest {
                    display_name: name.into(),
                    ..Default::default()
                },
                read(path, MAX)?,
            );
        }
        let dir = if path.file_name().is_some_and(|n| n == "pet.json") {
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
        } else {
            path
        };
        directory(dir)?;
        let raw: Value = serde_json::from_slice(&read(&dir.join("pet.json"), 64 * 1024)?)?;
        let mut meta: Manifest = serde_json::from_value(raw.clone())?;
        if meta.display_name.is_empty() {
            meta.display_name = raw["name"]
                .as_str()
                .or(raw["id"].as_str())
                .unwrap_or("Pet")
                .into()
        }
        if meta.spritesheet_path.is_empty() {
            meta.spritesheet_path = if dir.join("spritesheet.webp").is_file() {
                "spritesheet.webp"
            } else {
                "spritesheet.png"
            }
            .into();
        }
        component(&meta.spritesheet_path)?;
        let bytes = read(&dir.join(&meta.spritesheet_path), MAX)?;
        Self::parse(meta, bytes)
    }
    pub fn payload(&self) -> Value {
        json!({"meta":self.meta,"src":format!("data:image/{};base64,{}",self.ext,STANDARD.encode(&self.bytes))})
    }
    pub fn icon(&self, state: &str, unread: bool, frame: u32) -> Vec<u8> {
        let strip = self
            .meta
            .states
            .get(state)
            .unwrap_or(&self.meta.states["idle"]);
        let w = self.image.width() / self.meta.columns;
        let h = self.image.height() / self.meta.rows;
        let cell = self
            .image
            .crop_imm((frame % strip.frames) * w, h * strip.row, w, h);
        let mut icon = cell
            .resize_to_fill(44, 44, FilterType::Lanczos3)
            .into_rgba8();
        if unread {
            for y in 0i32..18 {
                for x in 26i32..44 {
                    let r = (x - 35).pow(2) + (y - 8).pow(2);
                    if r <= 64 {
                        icon.put_pixel(
                            x as u32,
                            y as u32,
                            image::Rgba(if r <= 36 {
                                [252, 74, 66, 255]
                            } else {
                                [255, 255, 255, 255]
                            }),
                        )
                    }
                }
            }
        }
        icon.into_raw()
    }
    pub fn save(&self, parent: &Path) -> Result<PathBuf> {
        fs::create_dir_all(parent)?;
        directory(parent)?;
        let stage = tempfile::tempdir_in(parent)?;
        fs::write(
            stage.path().join("pet.json"),
            serde_json::to_vec_pretty(&self.meta)?,
        )?;
        fs::write(stage.path().join(&self.meta.spritesheet_path), &self.bytes)?;
        let dest = parent.join(Uuid::new_v4().to_string());
        crate::skills::publish(stage.path(), &dest)?;
        Ok(dest)
    }
}
fn base() -> Result<PathBuf> {
    Ok(dirs::home_dir().context("Missing home")?.join(".turnraft"))
}
fn roots() -> Result<[(&'static str, PathBuf); 3]> {
    let codex = crate::locations::client_home(
        "codex",
        dirs::home_dir().context("Missing home")?.join(".codex"),
    );
    Ok([
        ("local", base()?.join("pets")),
        ("codex", codex.join("pets")),
        ("studio", base()?.join("pet-studio")),
    ])
}
pub fn by_id(id: &str) -> Result<Pack> {
    if id == "cat" {
        return Pack::parse(
            Manifest {
                display_name: "纸船猫".into(),
                ..Default::default()
            },
            include_bytes!("../ui/paper-cat.png").to_vec(),
        );
    }
    if id == "bird" {
        return Pack::parse(serde_json::from_str(EXAMPLE)?, BIRD.to_vec());
    }
    let (kind, dir) = id.split_once(':').context("Invalid pet ID")?;
    component(dir)?;
    let (_, root) = roots()?
        .into_iter()
        .find(|(k, _)| *k == kind)
        .context("Unknown directory")?;
    ensure!(root.is_absolute(), "Use an absolute pet directory");
    directory(&root)?;
    let path = root.join(dir);
    directory(&path)?;
    if kind == "studio" {
        Pack::load(&path.join("output"))
    } else {
        Pack::load(&path)
    }
}
pub fn catalog() -> Result<Value> {
    let mut list = vec![];
    let mut warnings = vec![];
    for (kind, root) in roots()? {
        if !root.is_absolute() {
            warnings.push(format!("{kind}: use an absolute pet directory"));
            continue;
        }
        if !root.try_exists()? {
            continue;
        }
        if directory(&root).is_err() {
            warnings.push(format!("Linked root {}", root.display()));
            continue;
        }
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if component(&name).is_err() || !entry.file_type()?.is_dir() {
                continue;
            }
            let id = format!("{kind}:{name}");
            if kind == "studio" && !entry.path().join("output/pet.json").is_file() {
                continue;
            }
            match by_id(&id) {
                Ok(p) => list.push(json!({"id":id,"name":p.meta.display_name,"path":entry.path()})),
                Err(e) => warnings.push(format!("{name} · {e}")),
            }
        }
    }
    list.sort_by_cached_key(|a| a["name"].to_string());
    Ok(json!({"items":list,"warnings":warnings}))
}
pub fn import(path: &Path) -> Result<String> {
    let p = Pack::load(path)?;
    let dest = p.save(&base()?.join("pets"))?;
    Ok(format!(
        "local:{}",
        dest.file_name().unwrap().to_string_lossy()
    ))
}
pub fn kit(dest: &Path) -> Result<()> {
    fs::create_dir(dest)?;
    for (path, data) in KIT {
        let p = dest.join(path);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, data)?;
    }
    Ok(())
}
pub fn studio(brief: &str, reference: Option<&Path>) -> Result<PathBuf> {
    make_workspace(brief, reference, false, None)
}
pub fn gameplay_studio(brief: &str, original: Option<&Value>) -> Result<PathBuf> {
    make_workspace(brief, None, true, original)
}
fn make_workspace(
    brief: &str,
    reference: Option<&Path>,
    game: bool,
    original: Option<&Value>,
) -> Result<PathBuf> {
    ensure!(
        !brief.trim().is_empty() && brief.len() <= 16000,
        "Enter a short brief"
    );
    let root = base()?.join("pet-studio");
    fs::create_dir_all(&root)?;
    directory(&root)?;
    let stage = tempfile::tempdir_in(&root)?;
    let dir = stage.path();
    kit(&dir.join("turnraft-pet"))?;
    let mut request = brief.to_string();
    if let Some(path) = reference {
        let bytes = read(path, MAX)?;
        let (_, ext) = decode(&bytes)?;
        fs::write(dir.join(format!("reference.{ext}")), bytes)?;
        request.push_str(&format!("\n\n参考文件 reference.{ext}"));
    }
    if let Some(value) = original {
        let pack = gameplay::parse(&serde_json::to_vec(value)?)?;
        fs::write(
            dir.join("base-gameplay.json"),
            serde_json::to_vec_pretty(&pack)?,
        )?;
        request.push_str("\n\nExtend base-gameplay.json as data only. Preserve existing IDs, increment version and write output/gameplay.json.");
    }
    fs::write(dir.join("REQUEST.md"), request)?;
    let task = if game {
        "Read turnraft-pet/GAMEPLAY.md and REQUEST.md. Create only output/gameplay.json and validate it."
    } else {
        "Read turnraft-pet/SKILL.md and REQUEST.md. Create the requested companion in output/ here."
    };
    for name in ["AGENTS.md", "CLAUDE.md"] {
        fs::write(
            dir.join(name),
            format!("{task} Do not modify anything outside this workspace."),
        )?;
    }
    let dest = root.join(Uuid::new_v4().to_string());
    crate::skills::publish(dir, &dest)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn maker_template_can_be_imported_without_scripts() {
        let tmp = tempfile::tempdir().unwrap();
        let tool = tmp.path().join("turnraft-pet");
        kit(&tool).unwrap();
        assert!(kit(&tool).is_err());
        let src = tool.join("assets/example");
        fs::write(src.join("hook.js"), "throw Error()").unwrap();
        let pet = Pack::load(&src).unwrap();
        assert_eq!(pet.meta.states["hang"].frames, 6);
        let to = pet.save(tmp.path()).unwrap();
        assert_eq!(fs::read_dir(&to).unwrap().count(), 2);
        let copy = Pack::load(&to).unwrap();
        assert_ne!(copy.icon("idle", false, 0), copy.icon("idle", true, 0));
        assert_ne!(copy.icon("idle", false, 0), copy.icon("work", false, 0));
        assert_eq!(pet.bytes, copy.bytes);
        assert!(by_id("studio:../foo").is_err());
    }
    #[test]
    fn standard_codex_grids_and_single_images() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        fs::write(
            path.join("pet.json"),
            r#"{"displayName":"Demo","spritesheetPath":"spritesheet.webp"}"#,
        )
        .unwrap();
        for h in [1872, 2288] {
            RgbaImage::from_pixel(1536, h, Rgba([1, 2, 3, 255]))
                .save(path.join("spritesheet.webp"))
                .unwrap();
            let p = Pack::load(path).unwrap();
            assert_eq!((p.meta.columns, p.meta.rows), (8, h / 208));
            assert_eq!(p.meta.states["work"].row, 7);
            assert_eq!(p.meta.states["idle"].frames, 6);
        }
        let file = path.join("one.png");
        RgbaImage::from_pixel(128, 64, Rgba([65, 120, 150, 255]))
            .save(&file)
            .unwrap();
        let single = Pack::load(&file).unwrap();
        assert_eq!(single.meta.states["idle"].frames, 1);
        assert_eq!(single.icon("hang", false, 0).len(), 44 * 44 * 4)
    }
    #[test]
    fn blocks_unsafe_or_broken_packages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        fs::write(path.join("spritesheet.png"), BIRD).unwrap();
        for file in [
            "../secret.png",
            "/private/file.png",
            "file:///tmp/cat.png",
            "https://example.org",
            "..",
            r"a\b",
        ] {
            fs::write(
                path.join("pet.json"),
                json!({"spritesheetPath":file}).to_string(),
            )
            .unwrap();
            assert!(Pack::load(path).is_err());
        }
        let mut bad: Value = serde_json::from_str(EXAMPLE).unwrap();
        bad["states"]["idle"]["frames"] = json!(7);
        fs::write(path.join("pet.json"), bad.to_string()).unwrap();
        assert!(Pack::load(path).is_err());
        fs::write(path.join("pet.json"), EXAMPLE).unwrap();
        RgbaImage::new(288, 336)
            .save(path.join("spritesheet.png"))
            .unwrap();
        assert!(Pack::load(path).is_err());
        #[cfg(unix)]
        {
            fs::rename(path.join("spritesheet.png"), path.join("other.png")).unwrap();
            std::os::unix::fs::symlink("other.png", path.join("spritesheet.png")).unwrap();
            assert!(Pack::load(path)
                .err()
                .unwrap()
                .to_string()
                .contains("regular"));
        }
    }
}
