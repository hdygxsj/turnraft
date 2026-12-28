//! Declarative gameplay only. The same checks apply to Agent workspaces,
//! user-picked files, the example and the CLI.
use super::{base, directory, read};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};
use uuid::Uuid;

pub const EXAMPLE: &[u8] = include_bytes!("../../skills/turnraft-pet/assets/gameplay.json");
const LIMIT: u64 = 64 * 1024;

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Gameplay {
    schema: String,
    id: String,
    version: u32,
    name: String,
    actions: Vec<Action>,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Action {
    id: String,
    name: String,
    kind: String,
    prop: String,
    seconds: u32,
    energy: i16,
    xp: u8,
    #[serde(default)]
    mood: u8,
    #[serde(default)]
    requires: Option<String>,
    #[serde(default = "one")]
    count: u8,
    #[serde(default)]
    souvenir: Option<String>,
    #[serde(default)]
    start: Option<String>,
    #[serde(default)]
    finish: Option<String>,
}
fn one() -> u8 {
    1
}
fn slug(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
fn text(s: &str, len: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= len && !s.chars().any(char::is_control)
}
pub fn parse(bytes: &[u8]) -> Result<Gameplay> {
    ensure!(
        bytes.len() <= LIMIT as usize,
        "gameplay.json exceeds 64 KiB"
    );
    let pack: Gameplay = serde_json::from_slice(bytes)?;
    ensure!(
        pack.schema == "turnraft/gameplay/v1",
        "Expected turnraft/gameplay/v1"
    );
    ensure!(
        slug(&pack.id) && pack.version > 0 && text(&pack.name, 40),
        "Invalid pack id, version or name"
    );
    ensure!(
        (1..=24).contains(&pack.actions.len()),
        "Expected 1–24 actions"
    );
    let mut known = HashSet::new();
    for action in &pack.actions {
        let id = &action.id;
        ensure!(
            slug(id) && text(&action.name, 32),
            "Invalid action id or name: {id}"
        );
        ensure!(
            matches!(
                action.prop.as_str(),
                "book"
                    | "music"
                    | "plane"
                    | "stars"
                    | "ball"
                    | "butterfly"
                    | "bubbles"
                    | "fireworks"
                    | "nap"
                    | "shift"
                    | "sprout"
            ),
            "{id}: unknown prop"
        );
        let (min, cost) = match action.kind.as_str() {
            "study" | "trip" | "quest" => (30, 5..=80),
            "job" => (90, 15..=80),
            "rest" => (30, -80..=-1),
            _ => anyhow::bail!("{id}: invalid kind"),
        };
        ensure!(
            (min..=3600).contains(&action.seconds) && cost.contains(&action.energy),
            "{id}: seconds must be {min}–3600 and energy in {cost:?}"
        );
        ensure!(
            action.mood <= 20 && action.xp <= 8 && (action.kind != "rest" || action.xp == 0),
            "{id}: invalid XP or mood"
        );
        if let Some(required) = &action.requires {
            ensure!(
                known.contains(required) && (1..=9).contains(&action.count),
                "{id}: requires an earlier action and count 1–9"
            );
        } else {
            ensure!(action.count == 1, "{id}: count without requires");
        }
        ensure!(known.insert(id), "{id}: duplicate action");
        for s in [&action.souvenir, &action.start, &action.finish]
            .into_iter()
            .flatten()
        {
            ensure!(text(s, 48), "{id}: text must be 1–48 characters");
        }
    }
    Ok(pack)
}
pub fn load(path: &Path) -> Result<Gameplay> {
    parse(&read(path, LIMIT)?)
}
pub fn output(id: &str) -> Result<Gameplay> {
    let id = Uuid::parse_str(id.strip_prefix("studio:").context("Invalid studio ID")?)?;
    let root = base()?.join("pet-studio");
    directory(&root)?;
    let dir = root.join(id.to_string());
    directory(&dir)?;
    let output = dir.join("output");
    directory(&output)?;
    load(&output.join("gameplay.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    #[test]
    fn sample_and_invalid_gameplay() {
        let pack = parse(EXAMPLE).unwrap();
        assert_eq!(pack.actions.len(), 4);
        assert!(parse(&serde_json::to_vec(&pack).unwrap()).is_ok());
        for (i, key, value) in [
            (0, "requires", json!("mail")),
            (1, "id", json!("sky")),
            (1, "seconds", json!(2)),
            (1, "energy", json!(-7)),
            (1, "pay", json!(999)),
            (2, "xp", json!(200)),
            (2, "prop", json!("../image")),
            (2, "count", json!(0)),
            (3, "xp", json!(1)),
            (3, "script", json!("alert()")),
            (3, "id", json!("__proto__")),
        ] {
            let mut input: Value = serde_json::from_slice(EXAMPLE).unwrap();
            input["actions"][i][key] = value;
            assert!(
                parse(&serde_json::to_vec(&input).unwrap()).is_err(),
                "{key}"
            );
        }
        assert!(output("studio:../../").is_err());
        assert!(parse(&vec![b' '; 65537]).is_err());
    }
}
