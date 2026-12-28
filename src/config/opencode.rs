//! OpenCode merges global config.json, opencode.json and opencode.jsonc, in that
//! order. Only patch the highest-priority file, never flatten the other layers.
use super::{digest, read_native, Stored};
use anyhow::{ensure, Context, Result};
use jsonc_parser::{
    cst::{CstInputValue, CstObject, CstRootNode},
    json, ParseOptions,
};
use std::path::{Path, PathBuf};

pub(super) fn paths(dir: &Path, explicit: Option<PathBuf>) -> Result<(PathBuf, Vec<PathBuf>)> {
    let mut layers = ["opencode.jsonc", "opencode.json", "config.json"]
        .map(|f| dir.join(f))
        .to_vec();
    let target = if let Some(path) = explicit {
        ensure!(
            matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("json" | "jsonc")
            ),
            "Expected an OpenCode JSON file"
        );
        path
    } else {
        let mut target = dir.join("opencode.json");
        for path in &layers {
            if path.is_symlink() || path.try_exists()? {
                target = path.clone();
                break;
            }
        }
        target
    };
    layers.retain(|path| path != &target);
    Ok((target, layers))
}

pub(super) fn document(text: &str) -> Result<CstRootNode> {
    let options = ParseOptions {
        allow_comments: true,
        allow_trailing_commas: true,
        allow_loose_object_property_names: false,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
        allow_bare_decimal_point_numbers: false,
        allow_non_finite_numbers: false,
        allow_extended_string_escapes: false,
    };
    CstRootNode::parse(text, &options).map_err(|_| anyhow::anyhow!("Invalid JSON/JSONC settings"))
}

fn parse(text: &str) -> Result<CstRootNode> {
    let doc = document(text)?;
    let root = doc.object_value().context("Expected a JSON object")?;
    for key in ["provider", "model"] {
        ensure!(
            root.properties()
                .iter()
                .filter(|p| p.decoded_name().as_deref() == Some(key))
                .count()
                <= 1,
            "Duplicate OpenCode setting"
        );
    }
    if let Some(provider) = root.get("provider") {
        ensure!(
            provider
                .object_value()
                .context("Invalid settings section")?
                .get("turnraft")
                .is_none(),
            "A native turnraft provider already exists"
        );
    }
    Ok(doc)
}

// Include other layers in the preview guard. A provider defined in any of
// them would merge into ours, potentially redirecting authenticated requests.
pub(super) fn check_layers(paths: &[PathBuf]) -> Result<Vec<String>> {
    paths
        .iter()
        .map(|path| {
            let text = read_native(path)?;
            if let Some(text) = &text {
                parse(text)?;
            }
            Ok(digest(text.as_deref()))
        })
        .collect()
}

pub(super) fn render(original: Option<&str>, stored: &Stored) -> Result<String> {
    let doc = parse(original.unwrap_or("{}\n"))?;
    let root: CstObject = doc.object_value().context("Expected a JSON object")?;
    let providers = root
        .object_value_or_create("provider")
        .context("Invalid settings section")?;
    let p = &stored.profile;
    let npm = if p.protocol == "anthropic" {
        "@ai-sdk/anthropic"
    } else {
        "@ai-sdk/openai-compatible"
    };
    let mut models = std::collections::BTreeMap::new();
    for id in std::iter::once(&p.model).chain(&p.models) {
        models.insert(id.clone(), json!({ "name": (id.as_str()) }));
    }
    let models = CstInputValue::Object(models.into_iter().collect());
    providers.append(
        "turnraft",
        json!({
            "name": (p.name.as_str()), "npm": npm,
            "options": { "baseURL": (p.endpoint.as_str()), "apiKey": (stored.secret.as_str()) },
            "models": models
        }),
    );
    if root.get("$schema").is_none() {
        root.append("$schema", "https://opencode.ai/config.json".into());
    }
    let model = format!("turnraft/{}", p.model);
    if let Some(prop) = root.get("model") {
        prop.set_value(model.into());
    } else {
        root.append("model", model.into());
    }
    Ok(doc.to_string())
}
