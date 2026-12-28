//! Drive the same CLI and review path as desktop exports with a disposable home.
use serde_json::{json, Value};
use std::{fs, path::PathBuf, process::Command};
use tempfile::{tempdir, TempDir};

const KEY: &str = "codex:87aaa56b-a142-4796-9999-010203040506";
const GIF: &str = "R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";

struct Sample {
    _dir: TempDir,
    home: PathBuf,
    source: PathBuf,
}

impl Sample {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let store = home.join(".codex/sessions/2026/12/28");
        fs::create_dir_all(&store).unwrap();
        let source = store.join(format!("rollout-test-{}.jsonl", &KEY[6..]));
        let project = home.join("project");
        fs::create_dir(&project).unwrap();
        let msg = |text: &str| json!({"type":"message","role":"user","content":text});
        let input = |s: &str| json!({"type":"input_text","text":s});
        let mut rows =
            vec![json!({"type":"session_meta","payload":{"id":&KEY[6..],"cwd":project}})];
        for payload in [
            msg("visible <script>sample</script>"),
            msg("-----BEGIN OPENSSH PRIVATE KEY-----"),
            msg("fake-body-marker"),
            msg("-----END OPENSSH PRIVATE KEY-----"),
            json!({"type":"function_call","call_id":"hidden-id","name":"HiddenTool","arguments":"{\"args\":\"password=example-marker\"}"}),
            json!({"type":"function_call_output","call_id":"hidden-id","output":"linked-marker"}),
            json!({"type":"function_call","call_id":"safe","name":"Read","arguments":"{}"}),
            json!({"type":"function_call_output","call_id":"safe","output":[input(&format!("前 {}",home.display())),{"type":"input_image","image_url":format!("data:image/gif;base64,{GIF}")},input(&format!("{}/后",home.display()))]}),
            msg("after"),
        ] {
            rows.push(json!({"type":"response_item","payload":payload}));
        }
        fs::write(
            &source,
            rows.iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        Self {
            _dir: dir,
            home,
            source,
        }
    }
    fn cli(&self, format: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_turnraft"));
        c.env_clear()
            .env("HOME", &self.home)
            .current_dir(&self.home)
            .args(["export", KEY, "--format", format]);
        c
    }
    fn review(&self, fmt: &str) -> Value {
        let output = self
            .cli(fmt)
            .args(["--dry-run", "--json"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        for marker in [
            "visible",
            "example-marker",
            "Read",
            "project",
            "hidden-id",
            "linked-marker",
            "fake-body-marker",
        ] {
            assert!(!report.to_string().contains(marker));
        }
        report
    }
}

#[test]
fn masked_exports_withhold_related_records_and_preserve_utf8_block_ranges() {
    let s = Sample::new();
    let before = fs::read(&s.source).unwrap();
    for fmt in ["md", "json", "html"] {
        let report = s.review(fmt);
        assert_eq!(report["records"], 9);
        assert_eq!(report["hidden_records"], 5);
        assert_eq!(report["images"], 1);
        let out = s.cli(fmt).output().unwrap();
        assert!(out.status.success());
        let body = String::from_utf8(out.stdout).unwrap();
        assert_eq!(report["bytes"], body.len());
        assert_eq!(body.matches("[REDACTED]").count(), 5);
        for marker in [
            "fake-body-marker",
            "linked-marker",
            "HiddenTool",
            "hidden-id",
            "example-marker",
            GIF,
            s.home.to_str().unwrap(),
        ] {
            assert!(!body.contains(marker), "{fmt} leaked {marker}");
        }
        for text in ["visible", "Read", "前 ~", "~/后", "after"] {
            assert!(body.contains(text));
        }
        if fmt == "html" {
            assert!(!body.contains("<script>"));
            assert!(body.contains("default-src 'none'"));
        }
        if fmt == "json" {
            let data: Value = serde_json::from_str(&body).unwrap();
            let result = &data["messages"][7];
            let text = result["text"].as_str().unwrap();
            for (idx, expected) in [(0, "前 ~"), (2, "~/后")] {
                let block = &result["detail"]["blocks"][idx];
                assert_eq!(
                    &text[block["start"].as_u64().unwrap() as usize
                        ..block["end"].as_u64().unwrap() as usize],
                    expected
                );
            }
        }
        let raw = String::from_utf8(s.cli(fmt).arg("--unmasked").output().unwrap().stdout).unwrap();
        assert!(
            raw.contains("linked-marker") && raw.contains("fake-body-marker") && !raw.contains(GIF)
        );
    }
    assert_eq!(before, fs::read(&s.source).unwrap());
}

#[test]
fn reviewed_export_checks_content_options_and_never_replaces_files() {
    let s = Sample::new();
    let plan = s.review("md");
    let token = plan["token"].as_str().unwrap();
    let save = |fmt: &str, args: &[&str]| {
        s.cli(fmt)
            .args(args)
            .args(["--review", token])
            .output()
            .unwrap()
    };
    assert!(!save("md", &["--output", "first.md", "--unmasked"])
        .status
        .success());
    assert!(!save("json", &["--output", "first.json"]).status.success());
    assert!(!save("md", &["--output", "first.json"]).status.success());
    assert!(!s.home.join("first.json").exists());
    let receipt = save("md", &["--output", "first.md", "--json"]);
    assert!(receipt.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&receipt.stdout).unwrap(),
        plan
    );
    let out = s.home.join("first.md");
    assert_eq!(
        fs::read(&out).unwrap(),
        s.cli("md").output().unwrap().stdout
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(out.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    fs::write(&out, "keep").unwrap();
    let files = || fs::read_dir(&s.home).unwrap().count();
    let count = files();
    assert!(!save("md", &["--output", "first.md"]).status.success());
    assert_eq!(fs::read_to_string(&out).unwrap(), "keep");
    #[cfg(unix)]
    {
        let link = s.home.join("link.md");
        std::os::unix::fs::symlink(&out, &link).unwrap();
        assert!(!save("md", &["--output", "link.md"]).status.success());
        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(&out).unwrap(), "keep");
        fs::remove_file(link).unwrap();
    }
    let updated = fs::read_to_string(&s.source)
        .unwrap()
        .replace("fake-body-marker", "other-body-marker");
    fs::write(&s.source, updated).unwrap();
    let changed = save("md", &["--output", "new.md"]);
    assert!(!changed.status.success());
    assert!(String::from_utf8_lossy(&changed.stderr).contains("preview expired"));
    assert!(!s.home.join("new.md").exists());
    assert_eq!(files(), count);
}

fn command(sample: &Sample, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_turnraft"));
    cmd.env_clear()
        .env("HOME", &sample.home)
        .current_dir(&sample.home)
        .args(args);
    cmd
}

fn run_json(sample: &Sample, args: &[&str]) -> Value {
    let out = command(sample, args).arg("--json").output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn continued(sample: &Sample) -> (String, PathBuf) {
    fs::create_dir(sample.home.join(".claude")).unwrap();
    let mut original = fs::read_to_string(&sample.source)
        .unwrap()
        .replace("visible <script>", "prefix-only-marker <script>");
    original.push('\n');
    original.push_str(&json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":"-----BEGIN PRIVATE KEY-----"}}).to_string());
    fs::write(&sample.source, original).unwrap();
    let receipt = run_json(sample, &["copy", KEY, "--to", "claude"]);
    let key = format!("claude:{}", receipt["id"].as_str().unwrap());
    let path = PathBuf::from(receipt["path"].as_str().unwrap());
    let out = command(sample, &["preview", &key, "--added-only", "--json"])
        .output()
        .unwrap();
    assert!(!out.status.success() && out.stdout.is_empty());
    fs::remove_file(&sample.source).unwrap();
    let mut contents = fs::read_to_string(&path).unwrap();
    let last: Value = serde_json::from_str(contents.lines().last().unwrap()).unwrap();
    let mut parent = last["uuid"].clone();
    for (i,(role,content)) in [
        ("assistant",json!([{"type":"text","text":"across-boundary"}])),
        ("assistant",json!([{"type":"text","text":"-----END PRIVATE KEY-----"}])),
        ("user",json!("Next request")),
        ("user",json!([{"type":"tool_result","tool_use_id":"hidden-id","content":"linked-to-earlier-secret"}])),
        ("assistant",json!([{"type":"tool_use","id":"new-id","name":"Read","input":{"path":"sample"}}])),
        ("user",json!([{"type":"tool_result","tool_use_id":"new-id","content":[{"type":"text","text":"added-result"},{"type":"image","source":{"type":"base64","media_type":"image/gif","data":GIF}}]}])),
        ("assistant",json!("All done")),
    ].into_iter().enumerate() {
        let id=json!(format!("new-{i}"));
        contents.push_str(&json!({"type":role,"uuid":id,"parentUuid":parent,"message":{"role":role,"content":content},"cwd":sample.home.join("project")}).to_string());
        contents.push('\n');
        parent=id;
    }
    fs::write(&path, contents).unwrap();
    (key, path)
}

#[test]
fn additions_only_read_verified_records_and_mask_across_the_boundary() {
    let sample = Sample::new();
    let (key, path) = continued(&sample);
    let journal = sample.home.join(".turnraft/copies.sqlite");
    let before = fs::read(&journal).unwrap();
    let dest = fs::read(&path).unwrap();
    let added = run_json(&sample, &["preview", &key, "--added-only"]);
    let first = added["first_record"].as_u64().unwrap();
    assert_eq!(first, 11);
    assert_eq!(added["image_offset"], 1);
    assert_eq!(added["messages"].as_array().unwrap().len(), 7);
    assert!(added.to_string().contains("across-boundary"));
    for marker in [
        "fixture-topic",
        "prefix-only-marker",
        "fake-body-marker",
        GIF,
        "project",
        "password=example-marker",
    ] {
        assert!(!added.to_string().contains(marker), "{marker}");
    }
    for format in ["json", "html", "md"] {
        let args = ["export", &key, "--added-only", "--format", format];
        let out = command(&sample, &args).output().unwrap();
        assert!(out.status.success());
        let body = String::from_utf8(out.stdout).unwrap();
        assert!(
            body.contains("Next request")
                && body.contains("added-result")
                && body.contains("All done")
        );
        assert!(body.contains("[REDACTED]"));
        for secret in [
            "across-boundary",
            "linked-to-earlier-secret",
            "hidden-id",
            "fake-body-marker",
            "prefix-only-marker",
            GIF,
        ] {
            assert!(!body.contains(secret), "{format}: {secret}");
        }
        if format == "json" {
            let doc: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(doc["first_record"], first);
            assert_eq!(doc["messages"].as_array().unwrap().len(), 7);
            assert!(doc.get("project").is_none());
        }
        let raw = command(&sample, &args).arg("--unmasked").output().unwrap();
        assert!(raw.status.success());
        let text = String::from_utf8(raw.stdout).unwrap();
        assert!(text.contains("across-boundary") && text.contains("linked-to-earlier-secret"));
        assert!(!text.contains("fake-body-marker") && !text.contains(GIF));
        let review = run_json(
            &sample,
            &[
                "export",
                &key,
                "--added-only",
                "--format",
                format,
                "--dry-run",
            ],
        );
        assert_eq!(review["records"], 7);
        assert_eq!(review["hidden_records"], 3);
        assert_eq!(
            review["withheld"],
            json!([
                {"record":11,"kind":"Assistant","reason":"private_key"},
                {"record":12,"kind":"Assistant","reason":"private_key"},
                {"record":14,"kind":"Tool result","reason":"linked_tool"}
            ])
        );
        assert_eq!(review["images"], 1);
        assert_eq!(review["bytes"], body.len());
        assert_eq!(review["first_record"], first);
        assert!(!review.to_string().contains("Next request"));
    }
    assert_eq!(fs::read(&journal).unwrap(), before);
    assert_eq!(fs::read(path).unwrap(), dest);
}

#[test]
fn additions_review_binds_range_and_refuses_edits_even_at_identical_counts() {
    let sample = Sample::new();
    let (key, path) = continued(&sample);
    let review = run_json(&sample, &["export", &key, "--added-only", "--dry-run"]);
    let full = run_json(&sample, &["export", &key, "--dry-run"]);
    let output = sample.home.join("new.md");
    let write = |scope: bool, token: &Value| {
        let mut cmd = command(
            &sample,
            &[
                "export",
                &key,
                "--review",
                token["token"].as_str().unwrap(),
                "--output",
                output.to_str().unwrap(),
            ],
        );
        if scope {
            cmd.arg("--added-only");
        }
        cmd.output().unwrap().status.success()
    };
    assert!(!write(true, &full) && !write(false, &review) && !output.exists());
    let previous = fs::read_to_string(&path).unwrap();
    fs::write(&path, previous.replace("Next request", "Changed request")).unwrap();
    assert!(!write(true, &review) && !output.exists());
    fs::write(&path, previous.replace("fake-body-marker", "earlier-edit")).unwrap();
    for args in [
        vec!["preview", &key, "--added-only"],
        vec!["export", &key, "--added-only", "--unmasked"],
    ] {
        let out = command(&sample, &args).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
    }
    assert!(!write(true, &review) && !output.exists());
    fs::write(&path, previous).unwrap();
    assert!(write(true, &review));
    let body = fs::read_to_string(&output).unwrap();
    assert!(body.contains("Next request") && !body.contains("fake-body-marker"));
    assert!(!write(true, &review));
    assert_eq!(fs::read_to_string(output).unwrap(), body);
}

#[test]
fn argument_lists_database_urls_and_auth_fields_are_masked_in_exports_and_copies() {
    let s = Sample::new();
    fs::create_dir(s.home.join(".claude")).unwrap();
    let mut input = fs::read_to_string(&s.source)
        .unwrap()
        .lines()
        .take(2)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let cases = [
        json!({"args":["deploy","--token","fictional-marker"]}),
        json!({"command":r#"["--password", "fictional-marker"]"#}),
        json!({"clientSecret":"fictional-marker"}),
        json!({"args":["--password","!fictional-marker"]}),
        json!({"command":"curl -b sid=fictional-marker https://example.test"}),
        json!({"refreshToken":"fictional-marker"}),
        json!({"config":"//example.test/:_authToken=fictional-marker"}),
        json!({"url":"postgres://:fictional-marker@example.test"}),
        json!({"command":"curl -u 'alice:fictional-marker' https://example.test"}),
        json!({"command":"curl --cookie 'sid=fictional-marker' https://example.test"}),
        json!({"command":"curl -H 'X-API-Key: fictional-marker' https://example.test"}),
    ];
    let n = cases.len();
    for (index, args) in cases.into_iter().enumerate() {
        let id = format!("pair-{index}");
        for payload in [
            json!({"type":"function_call","call_id":id,"name":"Deploy","arguments":args.to_string()}),
            json!({"type":"function_call_output","call_id":id,"output":"linked-marker"}),
        ] {
            input.push(json!({"type":"response_item","payload":payload}).to_string());
        }
    }
    let body = input.join("\n");
    fs::write(&s.source, &body).unwrap();
    for format in ["md", "json", "html"] {
        let report = s.review(format);
        assert_eq!(report["hidden_records"], 2 * n);
        assert_eq!(report["withheld"].as_array().unwrap().len(), 2 * n);
        assert!(!report.to_string().contains("fictional-marker"));
        assert!(!report.to_string().contains("pair-"));
        let name = format!("safe.{format}");
        let saved = s
            .cli(format)
            .args([
                "--review",
                report["token"].as_str().unwrap(),
                "--output",
                &name,
                "--json",
            ])
            .output()
            .unwrap();
        assert!(saved.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&saved.stdout).unwrap(),
            report
        );
        let safe = fs::read_to_string(s.home.join(name)).unwrap();
        assert!(safe.contains("visible"));
        assert_eq!(report["bytes"], safe.len());
        for marker in ["fictional-marker", "linked-marker", "pair-", "Deploy"] {
            assert!(!safe.contains(marker), "{format} exposed {marker}");
        }
        let raw = s.cli(format).arg("--unmasked").output().unwrap();
        assert!(String::from_utf8(raw.stdout)
            .unwrap()
            .contains("fictional-marker"));
    }
    let review = run_json(
        &s,
        &[
            "copy",
            KEY,
            "--to",
            "claude",
            "--dry-run",
            "--hide-sensitive",
        ],
    );
    assert_eq!(review["privacy"]["records"], n);
    assert_eq!(review["review"]["preservation"]["hidden_records"], 2 * n);
    assert!(!review.to_string().contains("fictional-marker"));
    let skipped = run_json(&s, &["copy", KEY, "--to", "claude", "--skip-sensitive"]);
    assert_eq!(skipped["reason"], "sensitive");
    let copy = run_json(
        &s,
        &[
            "copy",
            KEY,
            "--to",
            "claude",
            "--hide-sensitive",
            "--review",
            review["review"]["token"].as_str().unwrap(),
        ],
    );
    let preview = run_json(
        &s,
        &[
            "preview",
            &format!("claude:{}", copy["id"].as_str().unwrap()),
        ],
    );
    assert!(preview.to_string().contains("visible"));
    for marker in ["fictional-marker", "linked-marker", "pair-", "Deploy"] {
        assert!(!preview.to_string().contains(marker));
    }
    assert_eq!(fs::read_to_string(s.source).unwrap(), body);
}

#[test]
fn export_review_bounds_locations_but_masks_all_and_omits_links_for_raw_mode() {
    let sample = Sample::new();
    let mut text = fs::read_to_string(&sample.source).unwrap();
    for i in 0..45 {
        let row = json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":format!("password=unique-marker-{i}")}});
        text.push_str(&format!("\n{row}"));
    }
    fs::write(&sample.source, text).unwrap();
    let review = sample.review("md");
    assert_eq!(review["hidden_records"], 50);
    assert_eq!(review["withheld"].as_array().unwrap().len(), 32);
    assert_eq!(
        review["withheld"][0],
        json!({"record":2,"kind":"User","reason":"private_key"})
    );
    assert_eq!(
        review["withheld"][3],
        json!({"record":5,"kind":"Tool call","reason":"credential"})
    );
    assert_eq!(
        review["withheld"][4],
        json!({"record":6,"kind":"Tool result","reason":"linked_tool"})
    );
    assert!(!review.to_string().contains("unique-marker"));
    let text = command(&sample, &["export", KEY, "--dry-run"])
        .output()
        .unwrap();
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("#6 Tool result · linked tool record"));
    assert!(text.contains("and 18 more"));
    assert!(!text.contains("unique-marker"));
    let raw = run_json(&sample, &["export", KEY, "--dry-run", "--unmasked"]);
    assert_eq!(raw["hidden_records"], 0);
    assert!(raw.get("withheld").is_none());
    let body = String::from_utf8(sample.cli("md").output().unwrap().stdout).unwrap();
    assert_eq!(body.matches("[REDACTED]").count(), 50);
    assert!(!body.contains("unique-marker"));
}

#[test]
fn usage_counters_keep_tools_visible_but_never_whitelist_siblings() {
    let s = Sample::new();
    let mut input: Vec<String> = fs::read_to_string(&s.source)
        .unwrap()
        .lines()
        .take(2)
        .map(str::to_owned)
        .collect();
    let visible = [
        r#"{"input_tokens":1234,"max_tokens":2048}"#,
        r#"{"usage":{"cache_read_input_tokens":0,"output_tokens":50,"total_tokens":1284}}"#,
        r#"{"prompt_tokens":100,"completion_tokens":120,"reasoning_tokens":20}"#,
        r#"{ "inputTokens" : 100, "outputTokens": 20, "totalTokens": 120 }"#,
    ];
    let sensitive = [
        r#"{"input_tokens":1234,"password":"ab"}"#,
        r#"{"input_tokens":"private-marker","input_tokens":0}"#,
        r#"{"input_tokens":1234,"token":12}"#,
        r#"{"secret_input_tokens":1234}"#,
        r#"{"input_tokens":1234abc}"#,
        r#"{"input_tokens":1234,"details":{"cookie":"a"}}"#,
        r#"{"input_tokens":1234,"output_tokens":"private-marker"}"#,
        r#"{"input_tokens":1234,"refreshToken":"private-marker"}"#,
        r#"{"input_tokens":1234,"token_count":"private-marker"}"#,
    ];
    for (index, args) in visible.into_iter().chain(sensitive).enumerate() {
        let id = format!("pair-{index}");
        // Structured tool arguments are normalized by the adapter. Also test
        // the original bytes as tool output, including duplicate JSON keys.
        let result = if index < visible.len() {
            format!("public-usage {args}")
        } else {
            format!("linked-marker {args}")
        };
        for payload in [
            json!({"type":"function_call","call_id":id,"name":"Usage","arguments":args}),
            json!({"type":"function_call_output","call_id":id,"output":result}),
        ] {
            input.push(json!({"type":"response_item","payload":payload}).to_string());
        }
    }
    fs::write(&s.source, input.join("\n")).unwrap();
    for fmt in ["md", "html", "json"] {
        assert_eq!(s.review(fmt)["hidden_records"], 2 * sensitive.len());
        let out = String::from_utf8(s.cli(fmt).output().unwrap().stdout).unwrap();
        assert_eq!(out.matches("public-usage").count(), visible.len());
        assert!(!out.contains("private-marker") && !out.contains("linked-marker"));
    }
}

#[test]
fn manual_export_masks_are_bound_to_the_review_and_to_source_positions() {
    let s = Sample::new();
    let before = fs::read(&s.source).unwrap();
    for format in ["md", "html", "json"] {
        let base = s.review(format);
        let version = base["source_version"].as_str().unwrap();
        let options = [
            "--source-version",
            version,
            "--hide-record",
            "8",
            "--hide-record",
            "1",
        ];
        let inspect = |review: &Value, args: &[&str]| {
            let out = s
                .cli(format)
                .args(args)
                .args([
                    "--inspect-records",
                    review["token"].as_str().unwrap(),
                    "--json",
                ])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{:?}",
                String::from_utf8_lossy(&out.stderr)
            );
            serde_json::from_slice::<Value>(&out.stdout).unwrap()
        };
        let original = inspect(&base, &[]);
        assert_eq!(original.as_array().unwrap().len(), 9);
        assert_eq!(original[6]["name"], "Read");
        assert!(original[7]["text"].as_str().unwrap().contains("前 ~"));
        assert_eq!(original[1]["reason"], "private_key");
        for marker in ["fake-body-marker", "hidden-id", "linked-marker", GIF] {
            assert!(!original.to_string().contains(marker));
        }
        let review = run_json(
            &s,
            &[
                "export",
                KEY,
                "--format",
                format,
                "--dry-run",
                "--source-version",
                version,
                "--hide-record",
                "1",
                "--hide-record",
                "8",
            ],
        );
        assert_eq!(review["hidden_records"], 8);
        assert_eq!(review["withheld"][0]["reason"], "manual");
        assert_eq!(review["withheld"][6]["reason"], "linked_tool");
        let masked = inspect(&review, &options);
        assert_eq!(masked[7]["reason"], "manual");
        assert!(masked[8]["text"].as_str().unwrap().contains("after"));
        for marker in [
            "visible",
            "Read",
            "前",
            "safe",
            "hidden-id",
            "linked-marker",
            GIF,
        ] {
            assert!(!masked.to_string().contains(marker), "{marker}");
        }
        let file = format!("manual.{format}");
        let save = |params: &[&str]| {
            s.cli(format)
                .args(params)
                .args([
                    "--output",
                    &file,
                    "--review",
                    review["token"].as_str().unwrap(),
                ])
                .output()
                .unwrap()
        };
        // Selecting the call instead of its result produces the same bytes but a different decision.
        assert!(!save(&[
            "--source-version",
            version,
            "--hide-record",
            "1",
            "--hide-record",
            "7"
        ])
        .status
        .success());
        assert!(!save(&[]).status.success());
        assert!(!s.home.join(&file).exists());
        assert!(save(&options).status.success());
        let data = fs::read(s.home.join(&file)).unwrap();
        assert_eq!(data, s.cli(format).args(options).output().unwrap().stdout);
        let body = String::from_utf8(data).unwrap();
        assert_eq!(body.matches("[REDACTED]").count(), 8);
        assert!(body.contains("after"));
        assert!(
            !body.contains("visible <")
                && !body.contains("visible &lt;")
                && !body.contains("Read")
                && !body.contains("前")
        );
    }
    assert_eq!(fs::read(&s.source).unwrap(), before);
    let base = s.review("json");
    let version = base["source_version"].as_str().unwrap();
    let token = base["token"].as_str().unwrap();
    for args in [
        vec!["--inspect-records", "wrong", "--json"],
        vec!["--inspect-records", token, "--unmasked", "--json"],
        vec!["--hide-record", "1"],
        vec![
            "--source-version",
            version,
            "--hide-record",
            "1",
            "--unmasked",
        ],
        vec!["--source-version", version, "--hide-record", "0"],
        vec!["--source-version", version, "--hide-record", "10"],
        vec![
            "--source-version",
            version,
            "--hide-record",
            "1",
            "--hide-record",
            "1",
        ],
    ] {
        let out = s.cli("json").args(&args).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty(), "{args:?}");
    }
    fs::write(
        &s.source,
        String::from_utf8(before)
            .unwrap()
            .replace("visible", "changed"),
    )
    .unwrap();
    for args in [
        vec!["--inspect-records", token, "--json"],
        vec![
            "--source-version",
            version,
            "--hide-record",
            "1",
            "--dry-run",
        ],
    ] {
        let out = s.cli("json").args(args).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
    }
}

#[test]
fn manual_export_of_additions_only_accepts_absolute_positions_in_the_suffix() {
    let s = Sample::new();
    let (key, _) = continued(&s);
    let base = run_json(&s, &["export", &key, "--added-only", "--dry-run"]);
    let version = base["source_version"].as_str().unwrap();
    let options = [
        "export",
        &key,
        "--added-only",
        "--source-version",
        version,
        "--hide-record",
    ];
    let earlier = command(&s, &options).arg("10").output().unwrap();
    assert!(!earlier.status.success() && earlier.stdout.is_empty());
    let review = run_json(&s, &[&options[..], &["15", "--dry-run"]].concat());
    assert_eq!(review["hidden_records"], 5);
    let rows = run_json(
        &s,
        &[
            &options[..],
            &["15", "--inspect-records", review["token"].as_str().unwrap()],
        ]
        .concat(),
    );
    assert_eq!(rows.as_array().unwrap().len(), 7);
    assert_eq!(rows[0]["record"], 11);
    assert_eq!(rows[4]["reason"], "manual");
    assert_eq!(rows[5]["reason"], "linked_tool");
    for marker in ["prefix-only-marker", "across-boundary", "added-result", GIF] {
        assert!(!rows.to_string().contains(marker));
    }
}
