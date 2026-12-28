use super::*;

fn recover(c: &Config) -> Plan {
    let current = fs::read(&c.path).unwrap();
    assert!(c.change(None, None).is_err());
    let status = serde_json::to_value(c.status().unwrap()).unwrap();
    assert_eq!(status["conflict"], true);
    assert_eq!(status["recovery"], "available");
    let plan = c.restore_api(None).unwrap();
    assert!(!plan.fields.is_empty() && !plan.removes);
    let visible = serde_json::to_string(&(&status, &plan)).unwrap();
    assert!(!visible.contains("dummy-") && !visible.contains("native-secret"));
    assert_eq!(fs::read(&c.path).unwrap(), current);
    let plan = c.restore_api(Some(plan.version)).unwrap();
    assert!(c.status().unwrap().active.is_none());
    assert!(!c.status().unwrap().conflict);
    let snapshots = c
        .storage
        .parent()
        .unwrap()
        .join("snapshots")
        .join(digest(c.path.to_str()));
    let captured = fs::read_dir(snapshots)
        .unwrap()
        .map(|e| serde_json::from_slice::<Value>(&fs::read(e.unwrap().path()).unwrap()).unwrap())
        .find(|v| v["reason"] == "api-restore")
        .unwrap();
    assert_eq!(captured["body"].as_str().unwrap().as_bytes(), current);
    plan
}

#[test]
fn restore_preserves_a_new_mcp_server_after_the_switch() {
    let temp = tempfile::tempdir().unwrap();
    let c = test_config(temp.path(), "codex");
    fs::write(
        &c.path,
        "model = 'native'\nmodel_reasoning_effort = 'low'\nmodel_provider='native-service'\n",
    )
    .unwrap();
    let mut d = draft("dev", "openai-responses");
    d.profile.effort = "high".into();
    let id = c.save(d).unwrap();
    apply(&c, Some(id.clone()));
    let external=fs::read_to_string(&c.path).unwrap()+"\n# local edit\n[mcp_servers.demo]\ncommand = 'git'\n[model_providers.another]\nname='extra'\n";
    fs::write(&c.path, &external).unwrap();
    let mut staged = draft("staged", "openai-responses");
    staged.profile.id = id;
    c.save(staged).unwrap();
    let plan = recover(&c);
    assert!(plan.fields.contains(&"model_providers.turnraft"));
    let text = fs::read_to_string(&c.path).unwrap();
    assert!(text.contains("# local edit") && !text.contains("dummy-"));
    let doc: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(doc["model"].as_str(), Some("native"));
    assert_eq!(doc["model_provider"].as_str(), Some("native-service"));
    assert_eq!(doc["model_reasoning_effort"].as_str(), Some("low"));
    assert_eq!(doc["mcp_servers"]["demo"]["command"].as_str(), Some("git"));
    assert_eq!(
        doc["model_providers"]["another"]["name"].as_str(),
        Some("extra")
    );
}

#[test]
fn restore_claude_auth_and_aliases_preserves_new_env_and_checks_stale_plans() {
    let tmp = tempfile::tempdir().unwrap();
    let c = test_config(tmp.path(), "claude");
    fs::write(&c.path,r#"{"env":{"ANTHROPIC_API_KEY":"native-secret","ANTHROPIC_DEFAULT_SONNET_MODEL":"original"}}"#).unwrap();
    let mut profile = draft("dev", "bearer");
    profile
        .profile
        .aliases
        .insert("sonnet".into(), "model-b".into());
    apply(&c, Some(c.save(profile).unwrap()));
    let mut doc: Value = serde_json::from_slice(&fs::read(&c.path).unwrap()).unwrap();
    doc["env"]["LOCAL"] = "retain".into();
    fs::write(&c.path, doc.to_string()).unwrap();
    let stale = c.restore_api(None).unwrap();
    doc["permissions"] = json!({"deny":["Bash"]});
    fs::write(&c.path, doc.to_string()).unwrap();
    assert!(c.restore_api(Some(stale.version)).is_err());
    assert_eq!(fs::read_to_string(&c.path).unwrap(), doc.to_string());
    recover(&c);
    let after: Value = serde_json::from_slice(&fs::read(&c.path).unwrap()).unwrap();
    assert_eq!(
        after,
        json!({"permissions":{"deny":["Bash"]},"env":{"LOCAL":"retain","ANTHROPIC_API_KEY":"native-secret","ANTHROPIC_DEFAULT_SONNET_MODEL":"original"}})
    );
}

#[test]
fn jsonc_comments_and_other_providers_survive_recovery() {
    let tmp = tempfile::tempdir().unwrap();
    let c = test_config(tmp.path(), "opencode");
    fs::write(
        &c.path,
        "{\n// original\n\"model\":\"native/old\",\n\"provider\":{\"native\":{}},\n}\n",
    )
    .unwrap();
    apply(&c, Some(c.save(draft("local", "openai")).unwrap()));
    let external = fs::read_to_string(&c.path).unwrap().replacen(
        '{',
        "{\n// added after switch\n\"share\":\"disabled\",",
        1,
    );
    fs::write(&c.path, external).unwrap();
    recover(&c);
    let text = fs::read_to_string(&c.path).unwrap();
    assert!(text.contains("// added after switch") && text.contains("// original"));
    let after = opencode::document(&text).unwrap().to_serde_value().unwrap();
    assert_eq!(
        after,
        json!({"model":"native/old","provider":{"native":{}},"share":"disabled"})
    );
}

#[test]
fn recovery_keeps_files_that_only_acquired_external_settings_later() {
    for (app, proto) in [
        ("qoder-cli", "openai"),
        ("claude", "anthropic"),
        ("opencode", "openai"),
        ("codex", "openai-responses"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let c = test_config(tmp.path(), app);
        apply(&c, Some(c.save(draft("x", proto)).unwrap()));
        let active = fs::read_to_string(&c.path).unwrap();
        let external = if app == "codex" {
            format!("keep=true\n{active}")
        } else {
            active.replacen('{', "{\"keep\":true,", 1)
        };
        fs::write(&c.path, external).unwrap();
        recover(&c);
        let text = fs::read_to_string(&c.path).unwrap();
        assert!(
            text.contains("keep") && !text.contains("dummy-") && !text.contains("turnraft"),
            "{app}"
        );
    }
}

#[test]
fn edited_api_credentials_missing_files_and_ambiguous_settings_block_writes() {
    for (app, proto) in [
        ("qoder-cli", "openai"),
        ("claude", "anthropic"),
        ("opencode", "openai"),
        ("codex", "openai-responses"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let c = test_config(tmp.path(), app);
        fs::write(
            &c.path,
            if app == "codex" {
                "keep = true"
            } else {
                "{\"keep\":true}"
            },
        )
        .unwrap();
        apply(&c, Some(c.save(draft("dev", proto)).unwrap()));
        let active = fs::read_to_string(&c.path).unwrap();
        for edit in [
            active.replace("dummy-dev", "external-secret"),
            active.replace("gateway.example", "other.example"),
            active.replace("model-1", "model-edited"),
            "{invalid".to_string(),
        ] {
            assert_ne!(active, edit);
            fs::write(&c.path, &edit).unwrap();
            let status = serde_json::to_value(c.status().unwrap()).unwrap();
            assert!(matches!(
                status["recovery"].as_str(),
                Some("managed_changed" | "unverified")
            ));
            assert!(c.restore_api(None).is_err());
            assert!(c.restore_api(Some("guess".into())).is_err());
            assert_eq!(fs::read_to_string(&c.path).unwrap(), edit);
            assert!(!status.to_string().contains("external-secret"));
        }
        fs::remove_file(&c.path).unwrap();
        assert!(c.restore_api(None).is_err());
        assert!(!c.path.exists());
    }
}

#[test]
fn legacy_profiles_need_a_byte_exact_reconstruction() {
    let tmp = tempfile::tempdir().unwrap();
    let c = test_config(tmp.path(), "claude");
    let id = c.save(draft("dev", "anthropic")).unwrap();
    apply(&c, Some(id.clone()));
    let mut saved: Value = serde_json::from_slice(&fs::read(&c.storage).unwrap()).unwrap();
    saved["backup"].as_object_mut().unwrap().remove("managed");
    fs::write(&c.storage, saved.to_string()).unwrap();
    let active = fs::read_to_string(&c.path).unwrap();
    fs::write(&c.path, active.replacen('{', "{\"other\":true,", 1)).unwrap();
    assert!(c.restore_api(None).is_ok());
    let mut staged = draft("new", "anthropic");
    staged.profile.id = id;
    c.save(staged).unwrap();
    assert!(c.restore_api(None).is_err());
}

#[test]
fn duplicate_json_keys_are_rejected_before_switch_and_on_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let c = test_config(tmp.path(), "claude");
    let id = c.save(draft("dev", "anthropic")).unwrap();
    let ambiguous = r#"{"env":{"k":"first","\u006b":"second"}}"#;
    fs::write(&c.path, ambiguous).unwrap();
    assert!(c.change(Some(id.clone()), None).is_err());
    assert_eq!(fs::read_to_string(&c.path).unwrap(), ambiguous);
    fs::write(&c.path, "{}").unwrap();
    apply(&c, Some(id));
    let external = fs::read_to_string(&c.path)
        .unwrap()
        .replacen('{', r#"{"a":1,"a":2,"#, 1);
    fs::write(&c.path, &external).unwrap();
    assert!(c.restore_api(None).is_err());
    assert_eq!(fs::read_to_string(&c.path).unwrap(), external);
}

#[test]
fn recovery_never_follows_a_new_native_path() {
    let tmp = tempfile::tempdir().unwrap();
    let mut c = test_config(tmp.path(), "codex");
    apply(&c, Some(c.save(draft("dev", "openai-responses")).unwrap()));
    let current = fs::read_to_string(&c.path).unwrap() + "\n# new\n";
    fs::write(&c.path, &current).unwrap();
    let token = c.restore_api(None).unwrap().version;
    c.path = tmp.path().join("another.toml");
    fs::write(&c.path, &current).unwrap();
    let status = serde_json::to_value(c.status().unwrap()).unwrap();
    assert_eq!(status["recovery"], "path_changed");
    assert!(c.restore_api(Some(token)).is_err());
    assert_eq!(fs::read_to_string(&c.path).unwrap(), current);
}

#[test]
fn opencode_v2_detects_sibling_validates_preview_and_restores_jsonc() {
    use OpenCodeFormat::{V1, V2};
    let tmp = tempfile::tempdir().unwrap();
    let mut c = test_config(tmp.path(), "opencode");
    let lower = tmp.path().join("opencode.json");
    let legacy = tmp.path().join("config.json");
    let original = "{ // keep\n \"$schema\":\"custom\", \"model\":\"local/original\", }\n";
    fs::write(&c.path, original).unwrap();
    fs::write(&legacy, r#"{"provider":{"turnraft":{}}}"#).unwrap();
    c.layers = vec![legacy, lower.clone()];
    let mut p = draft("new", "openai-responses");
    p.profile.models.push("extra".into());
    let id = Some(c.save(p).unwrap());
    assert_eq!(c.status().unwrap().opencode_format, None);
    fs::write(&lower, r#"{"mcp":{"servers":{}}}"#).unwrap();
    assert_eq!(c.status().unwrap().opencode_format, Some(V2));
    assert!(c.change_with_format(id.clone(), None, Some(V1)).is_err());
    let plan = c.change(id.clone(), None).unwrap();
    assert_eq!(plan.fields, ["model", "providers.turnraft"]);
    assert!(!serde_json::to_string(&plan).unwrap().contains("dummy-"));
    fs::write(&lower, r#"{"providers":{"another":{}}}"#).unwrap();
    assert!(c.change(id.clone(), Some(plan.version)).is_err());
    assert_eq!(fs::read_to_string(&c.path).unwrap(), original);
    apply(&c, id.clone());
    let text = fs::read_to_string(&c.path).unwrap();
    assert!(text.contains("// keep"));
    let doc = recovery::values("opencode", &text).unwrap();
    assert_eq!(doc["$schema"], "custom");
    assert_eq!(doc["model"], "turnraft/model-1");
    let entry = &doc["providers"]["turnraft"];
    assert_eq!(
        entry["package"],
        "@opencode/ai/providers/openai-compatible/responses"
    );
    assert_eq!(entry["settings"]["apiKey"], "dummy-new");
    assert_eq!(entry["models"]["extra"]["name"], "extra");
    assert!(doc.get("provider").is_none());
    assert!(!c.status().unwrap().modified);
    assert!(c.change_with_format(id, None, Some(V1)).is_err());
    apply(&c, None);
    assert_eq!(fs::read_to_string(&c.path).unwrap(), original);
}

#[test]
fn opencode_format_is_bound_to_preview_and_rejects_ambiguous_settings() {
    use OpenCodeFormat::{V1, V2};
    let tmp = tempfile::tempdir().unwrap();
    let mut c = test_config(tmp.path(), "opencode");
    let lower = tmp.path().join("opencode.json");
    c.layers.push(lower.clone());
    let id = Some(c.save(draft("chat", "openai")).unwrap());
    let plan = c.change_with_format(id.clone(), None, Some(V1)).unwrap();
    assert!(c
        .change_with_format(id.clone(), Some(plan.version), Some(V2))
        .is_err());
    let responses = Some(c.save(draft("responses", "openai-responses")).unwrap());
    assert!(c.change_with_format(responses, None, Some(V1)).is_err());
    for invalid in [
        r#"{"providers":{"\u0074urnraft":{}}}"#,
        r#"{"providers":{},"pro\u0076iders":{}}"#,
        r#"{"providers":{},"provider":{}}"#,
        r#"{"providers":{},"mcp":{"local":{"enabled":false}}}"#,
    ] {
        fs::write(&lower, invalid).unwrap();
        assert!(c.change_with_format(id.clone(), None, Some(V2)).is_err());
    }
    assert!(!c.path.exists());
}

#[test]
fn opencode_v2_selective_recovery_preserves_external_servers_and_rejects_key_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let c = test_config(tmp.path(), "opencode");
    fs::write(&c.path, r#"{"providers":{},"model":"prior/model"}"#).unwrap();
    let id = c.save(draft("dev", "anthropic")).unwrap();
    apply(&c, Some(id));
    let mut doc = recovery::values("opencode", &fs::read_to_string(&c.path).unwrap()).unwrap();
    doc["providers"]["other"] = json!({"name":"other"});
    doc["mcp"] = json!({"servers":{"test":{"disabled":true}}});
    let text = doc.to_string();
    fs::write(&c.path, text.replace("dummy-dev", "changed-key")).unwrap();
    assert!(c.restore_api(None).is_err());
    fs::write(&c.path, format!("// local\n{text}")).unwrap();
    let plan = recover(&c);
    assert!(plan.fields.contains(&"providers.turnraft"));
    let after = fs::read_to_string(&c.path).unwrap();
    assert!(after.contains("// local"));
    let actual = recovery::values("opencode", &after).unwrap();
    assert_eq!(actual["model"], "prior/model");
    assert_eq!(actual["providers"], json!({"other":{"name":"other"}}));
    assert_eq!(actual["mcp"], doc["mcp"]);
    assert!(actual.get("$schema").is_none());
}
