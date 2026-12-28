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
