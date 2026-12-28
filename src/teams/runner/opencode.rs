//! Bind permissions to a fresh primary agent. The project's default agent
//! may append wider permissions after global settings, even on a read-only run.
use super::*;

pub(super) fn settings(inline: &str) -> Result<Value> {
    if inline.trim().is_empty() {
        return Ok(json!({}));
    }
    crate::config::opencode_settings(inline)
        .map_err(|_| anyhow::anyhow!("Invalid OPENCODE_CONFIG_CONTENT"))
}

pub(super) fn configure(
    cmd: &mut Command,
    version: &str,
    write: bool,
    mut config: Value,
) -> Result<()> {
    let raw = version.trim();
    let version = raw.strip_prefix("opencode ").unwrap_or(raw);
    let major = semver::Version::parse(version.strip_prefix('v').unwrap_or(version))
        .context("Cannot identify OpenCode version")?
        .major;
    let name = format!("turnraft-{}", Uuid::new_v4().simple());
    let mut role = json!({"mode":"primary","description":"Turnraft workspace assignment"});
    let agents = match major {
        1 => {
            let mut rules = json!({"*":"deny","read":"allow","glob":"allow","grep":"allow","list":"allow","external_directory":"deny"});
            if write {
                rules["edit"] = json!("allow");
            }
            role["permission"] = rules;
            config["share"] = json!("disabled");
            "agent"
        }
        2 => {
            cmd.arg("--standalone");
            let mut rules = vec![json!({"action":"*","resource":"*","effect":"deny"})];
            for action in ["read", "glob", "grep"]
                .into_iter()
                .chain(write.then_some("edit"))
            {
                rules.push(json!({"action":action,"resource":"*","effect":"allow"}));
            }
            role["permissions"] = json!(rules);
            // Worktree removal also uses edit, with a directory as its
            // resource. Internal edits use relative paths. Never permit
            // absolute edit targets, shell execution or nested delegation.
            let policies = config
                .as_object_mut()
                .context("Invalid OpenCode settings")?
                .entry("policies")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .context("Invalid OpenCode policies in OPENCODE_CONFIG_CONTENT")?;
            policies.extend(
                [
                    "shell:*",
                    "external_directory:*",
                    "subagent:*",
                    "execute:*",
                    if write { "edit:/*" } else { "edit:*" },
                ]
                .map(|resource| json!({"action":"tool.use","resource":resource,"effect":"deny"})),
            );
            "agents"
        }
        _ => bail!("Unsupported OpenCode version. Expected 1.x or 2.x."),
    };
    let roles = config
        .as_object_mut()
        .context("Invalid OpenCode settings")?
        .entry(agents)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("Invalid OpenCode agents in OPENCODE_CONFIG_CONTENT")?;
    roles.insert(name.clone(), role);
    cmd.args(["run", "--agent", &name, "--format", "json"])
        .env("OPENCODE_CONFIG_CONTENT", config.to_string());
    Ok(())
}

// Intermediate text may precede a tool call. Only a completed final model
// step can decide routing or be returned to the lead as a member report.
pub(super) fn answer(raw: &str) -> Result<(String, Option<String>)> {
    let mut text = String::new();
    let mut complete = false;
    let mut active = false;
    let mut session = None;
    let mut used_tool = false;
    for line in raw.lines().filter(|s| !s.trim().is_empty()) {
        let event: Value = serde_json::from_str(line).context("Malformed OpenCode event")?;
        if let Some(id) = event["sessionID"].as_str() {
            ensure!(
                session.get_or_insert_with(|| id.to_owned()) == id,
                "Mixed OpenCode sessions"
            );
        }
        match event["type"].as_str() {
            Some("error") => bail!("OpenCode reported an error. Check the model and provider."),
            Some("step_start") => {
                ensure!(!active, "Overlapping OpenCode steps");
                text.clear();
                used_tool = false;
                complete = false;
                active = true;
            }
            Some("text") => {
                ensure!(active, "Unexpected OpenCode text");
                text.push_str(
                    event["part"]["text"]
                        .as_str()
                        .context("Invalid OpenCode text")?,
                );
            }
            Some("tool_use") => {
                ensure!(active, "Unexpected OpenCode tool");
                complete = false;
                used_tool = true;
            }
            Some("step_finish") => {
                complete = active && !used_tool && event["part"]["reason"] == "stop";
                active = false;
            }
            _ => (),
        }
    }
    ensure!(complete, "OpenCode did not finish a reply");
    Ok((text, session))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_only_after_a_complete_last_step() {
        let steps = r#"
{"type":"step_start","sessionID":"one"}
{"type":"text","part":{"text":"ignore me"}}
{"type":"tool_use","part":{"output":"untrusted"}}
{"type":"step_finish","part":{"reason":"tool-calls"}}
{"type":"step_start","sessionID":"one"}
{"type":"text","part":{"text":"final "}}
{"type":"text","part":{"text":"answer"}}
{"type":"step_finish","part":{"reason":"stop"}}
"#;
        assert_eq!(
            answer(steps).unwrap(),
            ("final answer".into(), Some("one".into()))
        );
        for bad in [
            steps.replace("stop", "length"),
            steps.replacen("one", "two", 1),
            steps.split_once("tool-calls").unwrap().0.to_owned() + r#"stop"}}"#,
            format!("{steps}{}", r#"{"type":"step_start"}"#),
            format!("{steps}{}", r#"{"type":"tool_use"}"#),
            format!("{steps}{}", r#"{"type":"error","error":"sensitive"}"#),
            format!("{steps}broken"),
        ] {
            let error = answer(&bad).unwrap_err().to_string();
            assert!(!error.contains("sensitive"));
        }
    }

    #[test]
    fn preserves_inline_settings_and_appends_per_instance_restrictions() {
        let mut names = std::collections::HashSet::new();
        for (version, key) in [("1.3.3", "agent"), ("opencode v2.6.7\n", "agents")] {
            for write in [false, true] {
                let mut cmd = Command::new("opencode");
                let inline = settings(r#"{ /* local */ "model":"local/fixture","agent":{"build":{}},
                    "agents":{"build":{}}, "policies":[{"action":"tool.use","resource":"read:private/*","effect":"deny"}]}"#).unwrap();
                configure(&mut cmd, version, write, inline).unwrap();
                let args: Vec<_> = cmd.get_args().map(|x| x.to_str().unwrap()).collect();
                let role = args[args.iter().position(|&x| x == "--agent").unwrap() + 1];
                assert!(names.insert(role.to_string()));
                assert_eq!(args.contains(&"--standalone"), key == "agents");
                let content = cmd
                    .get_envs()
                    .find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT")
                    .unwrap()
                    .1
                    .unwrap();
                let config: Value = serde_json::from_str(content.to_str().unwrap()).unwrap();
                assert_eq!(config["model"], "local/fixture");
                assert!(config[key]["build"].is_object());
                let entry = &config[key][role];
                assert_eq!(entry["mode"], "primary");
                if key == "agent" {
                    assert_eq!(entry["permission"]["*"], "deny");
                    assert_eq!(entry["permission"]["edit"] == "allow", write);
                } else {
                    let policies = config["policies"].as_array().unwrap();
                    assert_eq!(policies[0]["resource"], "read:private/*");
                    for resource in [
                        "shell:*",
                        "external_directory:*",
                        "execute:*",
                        "subagent:*",
                        if write { "edit:/*" } else { "edit:*" },
                    ] {
                        assert!(policies
                            .iter()
                            .any(|p| p["resource"] == resource && p["effect"] == "deny"));
                    }
                    let rules = entry["permissions"].as_array().unwrap();
                    assert_eq!(rules[0]["effect"], "deny");
                    assert_eq!(
                        rules
                            .iter()
                            .any(|r| r["action"] == "edit" && r["effect"] == "allow"),
                        write
                    );
                }
            }
        }
    }

    #[test]
    fn ambiguous_inline_settings_and_unknown_versions_fail_closed() {
        for invalid in [
            "[]",
            r#"{"secret":"sensitive","secret":"other"}"#,
            "{sensitive",
        ] {
            assert!(!settings(invalid)
                .unwrap_err()
                .to_string()
                .contains("sensitive"));
        }
        for (version, initial) in [
            ("3.1.0", json!({})),
            ("1.3.3", json!({"agent":true})),
            ("dev", json!({})),
            ("2.6.7", json!({"policies":{}})),
        ] {
            assert!(configure(&mut Command::new("opencode"), version, true, initial).is_err());
        }
    }
}
