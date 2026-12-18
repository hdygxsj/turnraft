//! Batch plans contain metadata only. Each conversation is validated and
//! published independently, so one bad transcript need not lose other copies.
use crate::{Library, Receipt, Skipped};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};

#[derive(Serialize)]
pub struct ProjectItem {
    pub key: String,
    pub version: String,
    pub targets: Vec<&'static str>,
    pub count: usize,
    pub skipped: Skipped,
    pub issue: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Selection {
    pub key: String,
    pub version: String,
}

#[derive(Serialize)]
pub struct Outcome {
    pub key: String,
    pub receipt: Option<Receipt>,
    pub error: Option<String>,
}

fn validate<'a>(project: &Path, keys: impl Iterator<Item = &'a str>) -> Result<()> {
    ensure!(
        project.is_absolute() && project.parent().is_some(),
        "Choose an absolute project folder."
    );
    let mut seen = HashSet::new();
    for key in keys {
        ensure!(seen.insert(key), "Duplicate session in selection");
    }
    ensure!(!seen.is_empty(), "Select at least one session");
    Ok(())
}

impl Library {
    pub fn preview_project(&self, project: &Path, keys: &[String]) -> Result<Vec<ProjectItem>> {
        validate(project, keys.iter().map(String::as_str))?;
        let mut items = Vec::with_capacity(keys.len());
        for key in keys {
            let result = self.preview(key).and_then(|p| {
                ensure!(
                    p.chat.project == project,
                    "Session belongs to another project"
                );
                Ok(ProjectItem {
                    key: key.clone(),
                    version: p.version,
                    targets: p.targets,
                    count: p.chat.messages.len(),
                    skipped: p.chat.skipped,
                    issue: p.blocked.map(str::to_owned),
                })
            });
            items.push(result.unwrap_or_else(|e| ProjectItem {
                key: key.clone(),
                version: String::new(),
                targets: vec![],
                count: 0,
                skipped: Skipped::default(),
                issue: Some(e.to_string()),
            }));
        }
        Ok(items)
    }

    pub fn migrate_project(
        &self,
        project: &Path,
        to: &str,
        items: &[Selection],
    ) -> Result<Vec<Outcome>> {
        validate(project, items.iter().map(|s| s.key.as_str()))?;
        Ok(items
            .iter()
            .map(|s| {
                let result = self.preview(&s.key).and_then(|plan| {
                    ensure!(
                        plan.chat.project == project,
                        "Session belongs to another project"
                    );
                    self.publish(plan, to, &s.version)
                });
                match result {
                    Ok(receipt) => Outcome {
                        key: s.key.clone(),
                        receipt: Some(receipt),
                        error: None,
                    },
                    Err(e) => Outcome {
                        key: s.key.clone(),
                        receipt: None,
                        error: Some(e.to_string()),
                    },
                }
            })
            .collect())
    }
}
