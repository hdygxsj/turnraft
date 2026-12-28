//! Patch one global OpenCode file without flattening its JSONC layers.
//! OpenCode 1.3.3 also reads config.json. Version 2.6.7 ignores that legacy file.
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

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum OpenCodeFormat {
    V1,
    V2,
}
use OpenCodeFormat::{V1, V2};

impl OpenCodeFormat {
    pub(super) fn fields(self, original: Option<&str>) -> Result<Vec<&'static str>> {
        let mut fields = vec![
            "model",
            match self {
                V1 => "provider.turnraft",
                V2 => "providers.turnraft",
            },
        ];
        if document(original.unwrap_or("{}"))?
            .object_value()
            .context("Expected a JSON object")?
            .get("$schema")
            .is_none()
        {
            fields.push("$schema");
        }
        Ok(fields)
    }
}

fn merge(format: &mut Option<OpenCodeFormat>, next: OpenCodeFormat) -> Result<()> {
    ensure!(
        format.is_none_or(|current| current == next),
        "Conflicting OpenCode formats. Check provider, providers and MCP settings."
    );
    *format = Some(next);
    Ok(())
}

fn inspect(text: &str, format: &mut Option<OpenCodeFormat>) -> Result<()> {
    // Reject duplicate (including escaped) property names before checking
    // collisions. A second declaration could merge credentials or endpoints.
    let doc = super::recovery::values("opencode", text)?;
    for (name, version) in [("provider", V1), ("providers", V2)] {
        if let Some(section) = doc.get(name) {
            let map = section
                .as_object()
                .context("Invalid OpenCode provider section")?;
            ensure!(
                !map.contains_key("turnraft"),
                "A native turnraft provider already exists"
            );
            merge(format, version)?;
        }
    }
    if let Some(layout) = super::vault::opencode_mcp_layout(&doc)? {
        merge(format, if layout == "servers" { V2 } else { V1 })?;
    }
    Ok(())
}

// A status hint is advisory. The switch repeats these checks under the
// profile lock and binds the preview to the contents of every loaded layer.
pub(super) fn inspect_layers(
    original: Option<&str>,
    paths: &[PathBuf],
    mut format: Option<OpenCodeFormat>,
) -> Result<(Option<OpenCodeFormat>, Vec<String>)> {
    if let Some(text) = original {
        inspect(text, &mut format)?;
    }
    let mut hashes = Vec::new();
    // Read current filenames before config.json so a v2 marker in either
    // current layer excludes the legacy-only file.
    for path in paths
        .iter()
        .filter(|p| !legacy(p))
        .chain(paths.iter().filter(|p| legacy(p)))
    {
        if format == Some(V2) && legacy(path) {
            continue;
        }
        let text = read_native(path)?;
        if let Some(text) = text.as_deref() {
            inspect(text, &mut format)?;
        }
        hashes.push(digest(text.as_deref()));
    }
    Ok((format, hashes))
}

pub(super) fn legacy(path: &Path) -> bool {
    path.file_name().is_some_and(|f| f == "config.json")
}

pub(super) fn render(
    original: Option<&str>,
    stored: &Stored,
    format: OpenCodeFormat,
) -> Result<String> {
    if let Some(text) = original {
        inspect(text, &mut Some(format))?;
    }
    let doc = document(original.unwrap_or("{}\n"))?;
    let root: CstObject = doc.object_value().context("Expected a JSON object")?;
    let providers = root
        .object_value_or_create(match format {
            V1 => "provider",
            V2 => "providers",
        })
        .context("Invalid settings section")?;
    let p = &stored.profile;
    let mut models = std::collections::BTreeMap::new();
    for id in std::iter::once(&p.model).chain(&p.models) {
        models.insert(id.clone(), json!({ "name": (id.as_str()) }));
    }
    let models = CstInputValue::Object(models.into_iter().collect());
    let entry = match format {
        V1 => {
            ensure!(
                p.protocol != "openai-responses",
                "OpenAI Responses requires OpenCode 2"
            );
            let npm = if p.protocol == "anthropic" {
                "@ai-sdk/anthropic"
            } else {
                "@ai-sdk/openai-compatible"
            };
            json!({
                "name": (p.name.as_str()), "npm": npm,
                "options": { "baseURL": (p.endpoint.as_str()), "apiKey": (stored.secret.as_str()) },
                "models": models
            })
        }
        V2 => {
            let package = match p.protocol.as_str() {
                "anthropic" => "@opencode/ai/providers/anthropic-compatible",
                "openai-responses" => "@opencode/ai/providers/openai-compatible/responses",
                _ => "@opencode/ai/providers/openai-compatible",
            };
            json!({
                "name": (p.name.as_str()), "package": package,
                "settings": { "baseURL": (p.endpoint.as_str()), "apiKey": (stored.secret.as_str()) },
                "models": models
            })
        }
    };
    providers.append("turnraft", entry);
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
