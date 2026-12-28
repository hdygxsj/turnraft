use super::*;

fn session(c: &Config, project: &str, provider: &str, source: Value) -> PathBuf {
    let folder = c.path.parent().unwrap().join("sessions/2026/12/01");
    fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4();
    let path = folder.join(format!("rollout-demo-{id}.jsonl"));
    let header = json!({"type":"session_meta","payload":{"id":id.to_string(),"source":source,"cwd":project,"model_provider":provider,"instructions":"private-marker"}});
    fs::write(&path, format!("{header}\ninvalid body, never parsed\n")).unwrap();
    path
}
fn report(plan: Plan) -> Value {
    let value = serde_json::to_value(plan.codex_history).unwrap();
    let raw = value.to_string();
    for private in [
        "private-marker",
        "dummy-",
        "gateway.example",
        "rollout-",
        "native-secret",
    ] {
        assert!(!raw.contains(private));
    }
    value
}

#[test]
fn only_unique_interactive_headers_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let c = test_config(dir.path(), "codex");
    c.save(draft("first", "openai-responses")).unwrap();
    let id = Some(c.status().unwrap().profiles[0].id.clone());
    session(&c, "/one/app", "openai", json!("cli"));
    session(&c, "/two/app", "openai", json!("vscode"));
    session(&c, "/one/app", "turnraft", json!("cli"));
    session(&c, "/other", "unrelated", json!("cli"));
    for source in [
        json!("exec"),
        json!("appServer"),
        json!({"subagent":"review"}),
    ] {
        session(&c, "/background", "openai", source);
    }
    session(&c, "/unknown", "openai", json!("unknown"));
    session(&c, "relative", "openai", json!("cli"));
    session(&c, "/missing", "", json!("cli"));
    let duplicate = session(&c, "/duplicate", "openai", json!("cli"));
    fs::copy(
        &duplicate,
        duplicate.with_file_name(
            duplicate
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .replace("demo", "copy"),
        ),
    )
    .unwrap();
    fs::write(session(&c, "/invalid", "openai", json!("cli")), b"{").unwrap();
    let plan = c.change(id.clone(), None).unwrap();
    let version = plan.version.clone();
    assert_eq!(
        report(plan),
        json!({"mode":"provider_changed","leaving":2,"returning":1,"rerouted":0,"unchecked":5,"project_count":2,"projects":[
            {"path":"/one/app","leaving":1,"returning":1,"rerouted":0},
            {"path":"/two/app","leaving":1,"returning":0,"rerouted":0}
        ]})
    );
    assert!(!c.path.exists());
    session(&c, "/another", "openai", json!("cli"));
    assert!(report(c.change(id, Some(version)).unwrap()).is_null());
    let restored = report(c.change(None, None).unwrap());
    assert_eq!(restored["leaving"], 1);
    assert_eq!(restored["returning"], 3);
}

#[test]
fn endpoint_changes_and_selective_recovery_share_the_estimate() {
    let dir = tempfile::tempdir().unwrap();
    let c = test_config(dir.path(), "codex");
    fs::write(&c.path, "model='native'\n").unwrap();
    session(&c, "/one", "openai", json!("cli"));
    session(&c, "/two", "turnraft", json!("cli"));
    for (name, endpoint) in [
        ("first", "https://gateway.example/v1"),
        ("same", "https://gateway.example/v1/"),
        ("second", "https://gateway.example/v2"),
    ] {
        let mut profile = draft(name, "openai-responses");
        profile.profile.endpoint = endpoint.into();
        c.save(profile).unwrap();
    }
    let id = |name: &str| {
        Some(
            c.status()
                .unwrap()
                .profiles
                .into_iter()
                .find(|p| p.name == name)
                .unwrap()
                .id,
        )
    };
    apply(&c, id("first"));
    assert!(report(c.change(id("same"), None).unwrap()).is_null());
    let change = report(c.change(id("second"), None).unwrap());
    assert_eq!(change["mode"], "endpoint_changed");
    assert_eq!(change["rerouted"], 1);
    assert_eq!(change["leaving"], 0);
    assert_eq!(change["projects"][0]["path"], "/two");
    let before = report(c.change(None, None).unwrap());
    let modified = fs::read_to_string(&c.path).unwrap() + "\n[mcp_servers.demo]\ncommand='git'\n";
    fs::write(&c.path, &modified).unwrap();
    assert_eq!(report(c.restore_api(None).unwrap()), before);
    assert_eq!(fs::read_to_string(&c.path).unwrap(), modified);
}

#[test]
fn startup_profile_override_does_not_predict_visibility() {
    let dir = tempfile::tempdir().unwrap();
    let c = test_config(dir.path(), "codex");
    fs::write(
        &c.path,
        "profile='office'\n[profiles.office]\nmodel_provider='native-secret'\n",
    )
    .unwrap();
    session(&c, "/one", "openai", json!("cli"));
    c.save(draft("first", "openai-responses")).unwrap();
    let id = Some(c.status().unwrap().profiles[0].id.clone());
    let estimate = report(c.change(id, None).unwrap());
    assert_eq!(estimate["mode"], "unknown");
    assert_eq!(estimate["project_count"], 0);
}
