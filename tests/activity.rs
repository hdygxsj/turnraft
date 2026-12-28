use serde_json::{json, Value};
use std::{fs, path::Path};
use turnraft::Library;

fn write(home: &Path, file: &str, records: &[Value]) {
    let file = home.join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(
        file,
        records
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
}
const CODEX: &str = "sessions/2026/12/18/rollout-sample-109a61dc-92e3-4bf0-9103-69f3309b4299.jsonl";
const CLAUDE: &str = "projects/test/80c16bc5-1230-487a-9881-cc30637218c4.jsonl";

#[test]
fn codex_nested_events_are_counted_once_and_jump_to_parent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let record = |kind: &str, payload: Value| json!({"timestamp":"2026-02-01T16:30:00Z","type":kind,"payload":payload});
    let response = |p| record("response_item", p);
    let event = |item| record("event_msg", json!({"type":"item_completed","item":item}));
    let mcp = event(
        json!({"type":"McpToolCall","server":"repo","tool":"review","id":"a","arguments":{"secret":"never show"}}),
    );
    write(
        root,
        CODEX,
        &[
            response(
                json!({"type":"message","role":"user","content":[{"type":"input_text","text":"mention mcp__foo__bar and /tmp/fake/SKILL.md"}]}),
            ),
            response(
                json!({"type":"function_call","namespace":"mcp__repo","name":"review","arguments":"{}","call_id":"a"}),
            ),
            mcp.clone(),
            mcp,
            response(json!({"type":"function_call_output","call_id":"a","output":"never show"})),
            response(
                json!({"type":"custom_tool_call","name":"exec","call_id":"b","input":"never show"}),
            ),
            event(
                json!({"type":"CommandExecution","id":"exec-1","status":"completed","command":["zsh","-lc","ls */SKILL.md; head -50 '/my files/skills/reader/SKILL.md' ; cat /skills/reader/SKILL.md"]}),
            ),
            event(
                json!({"type":"McpToolCall","id":"exec-2","server":"apps","tool":"git.search","status":"failed"}),
            ),
            event(
                json!({"type":"CommandExecution","id":"exec-3","status":"failed","command":["cat","/bad/SKILL.md"]}),
            ),
            response(
                json!({"type":"message","role":"user","content":[{"type":"input_text","text":"<skill>\n<name>drawing</name>\nnever show</skill>"}]}),
            ),
        ],
    );
    let data = Library::new(root.into(), root.into()).activity().unwrap();
    assert_eq!(data["unreadable"], 0);
    assert!(!data.to_string().contains("never show"));
    let hits = data["sessions"][0]["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 4);
    for (i, (name, index)) in [
        ("repo", Some(1)),
        ("reader", Some(3)),
        ("apps", Some(3)),
        ("drawing", None),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(hits[i]["name"], *name);
        assert_eq!(hits[i]["index"], json!(index));
        assert!(hits[i]["ts"].is_number());
    }
}

#[test]
fn active_branch_skips_mentions_failed_reads_and_duplicate_ids() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let call = |name: &str, id: &str, input: Value| json!({"type":"tool_use","name":name,"id":id,"input":input});
    write(
        root,
        CLAUDE,
        &[
            json!({"uuid":"1","type":"user","message":{"content":"please review"}}),
            json!({"uuid":"side","parentUuid":"1","type":"assistant","message":{"content":[call("Skill","old",json!({"skill":"skip"}))]}}),
            json!({"uuid":"2","parentUuid":"1","type":"assistant","message":{"content":[
                call("Skill","a",json!({"skill":"plugin:review"})),
                call("Skill","a",json!({"skill":"plugin:review"})),
                call("Skill","b",json!({"skill":"plugin:review"})),
                call("Read","bad",json!({"file_path":"/skills/broken/SKILL.md"})),
                call("Read","c",json!({"file_path":"/skills/notes/SKILL.md"})),
                call("Bash","d",json!({"command":"ls /demo/SKILL.md; echo cat /example/SKILL.md; cat > /write/SKILL.md"})),
                call("mcp__github__get_issue","e",json!({})),
                call("call_mcp_tool","f",json!({"server_name":"docs","tool_name":"lookup"}))
            ]}}),
            json!({"uuid":"3","parentUuid":"2","type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"bad","content":"failure","is_error":true}]}}),
        ],
    );
    write(
        root,
        CODEX,
        &[json!({"type":"event_msg","payload":{"type":"thread_rolled_back"}})],
    );
    let data = Library::new(root.into(), root.into()).activity().unwrap();
    assert_eq!(data["unreadable"], 1);
    let hits = data["sessions"][0]["hits"].as_array().unwrap();
    assert_eq!(
        hits.iter()
            .map(|h| h["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["plugin:review", "plugin:review", "notes", "github", "docs"]
    );
    assert!(hits.iter().all(|h| h["ts"].is_null()));
    assert_eq!(hits[2]["evidence"], "read");
    assert_eq!(hits[3]["tool"], "get_issue");
}

#[test]
fn codex_reused_call_and_nested_event_ids_resolve_within_their_turn() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut records = vec![];
    for name in ["first", "second"] {
        let response = |payload| json!({"type":"response_item","payload":payload});
        records.push(response(
            json!({"type":"message","role":"user","content":name}),
        ));
        for (id, call, server) in [("a", "mcp__docs__search", "docs"), ("b", "exec", "repo")] {
            records.push(response(
                json!({"type":"function_call","name":call,"call_id":id,"arguments":"{}"}),
            ));
            let event = json!({"type":"event_msg","payload":{"type":"item_completed","item":{
                "type":"McpToolCall","server":server,"tool":"search","id":if id=="a"{id}else{"exec-1"}
            }}});
            records.extend([event.clone(), event]);
            records.push(response(
                json!({"type":"function_call_output","call_id":id,"output":"ok"}),
            ));
        }
    }
    write(root, CODEX, &records);
    let data = Library::new(root.into(), root.into()).activity().unwrap();
    let hits = data["sessions"][0]["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 4);
    for (hit, (index, server)) in
        hits.iter()
            .zip([(1, "docs"), (3, "repo"), (6, "docs"), (8, "repo")])
    {
        assert_eq!(hit["index"], index);
        assert_eq!(hit["name"], server);
    }
}

#[test]
fn activity_distinguishes_verified_copies_continuations_and_edited_history() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let lib = Library::new(root.into(), root.into());
    let mut records = vec![];
    for (i, failed) in [true, false, false].into_iter().enumerate() {
        let first = i * 3;
        let mut emit = |role: &str, content: Value| {
            let n = records.len();
            records.push(
                json!({"uuid":n.to_string(),"parentUuid":n.checked_sub(1).map(|n|n.to_string()),
                "type":role,"cwd":root,"message":{"role":role,"content":content}}),
            );
        };
        emit("user", json!(format!("Review {first}")));
        emit(
            "assistant",
            json!([
                {"type":"tool_use","id":"a","name":"mcp__repo__read","input":{}},
                {"type":"tool_use","id":"b","name":"Read","input":{"file_path":"/skills/draw/SKILL.md"}}
            ]),
        );
        emit(
            "user",
            json!([
                {"type":"tool_result","tool_use_id":"b","content":if i==1 {"[Tool error]\nprivate-result"} else {"private-result"},"is_error":failed},
                {"type":"tool_result","tool_use_id":"a","content":"private-result"}
            ]),
        );
    }
    write(root, CLAUDE, &records);
    let key = "claude:80c16bc5-1230-487a-9881-cc30637218c4";
    let report = lib.activity().unwrap();
    let hit_indices = |row: &Value| {
        row["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["index"].as_u64().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(hit_indices(&report["sessions"][0]), [1, 6, 7, 11, 12]);
    let copy = lib
        .migrate(key, "codex", &lib.preview(key).unwrap().version)
        .unwrap();
    let copied = || {
        let report = lib.activity().unwrap();
        assert!(!report.to_string().contains("private-result"));
        report["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["row"]["app"] == "codex")
            .unwrap()
            .clone()
    };
    assert_eq!(copied()["hits"].as_array().unwrap().len(), 5);
    assert!(copied()["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["copied"] == true));
    let mut text = fs::read_to_string(&copy.path).unwrap();
    for p in [
        json!({"type":"message","role":"user","content":"Continue"}),
        json!({"type":"function_call","name":"mcp__repo__read","call_id":"a","arguments":"{}"}),
        json!({"type":"function_call_output","call_id":"a","output":"private-result"}),
        // Literal text from the client outside the receipt has no special meaning.
        json!({"type":"function_call","name":"Read","call_id":"b","arguments":r#"{"file_path":"/skills/ok/SKILL.md"}"#}),
        json!({"type":"function_call_output","call_id":"b","output":"[Tool error]\nprivate-result"}),
    ] {
        text.push_str(&format!(
            "{}\n",
            json!({"type":"response_item","payload":p})
        ));
    }
    fs::write(&copy.path, &text).unwrap();
    let extended = copied();
    let new = extended["hits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["copied"] != true)
        .collect::<Vec<_>>();
    assert_eq!(new.len(), 2);
    assert_eq!(new[0]["index"], 16);
    assert_eq!(new[1]["index"], 18);
    fs::remove_file(root.join(CLAUDE)).unwrap();
    assert_eq!(copied(), extended);
    fs::write(&copy.path, text.replace("Review 0", "edited")).unwrap();
    let changed = copied();
    assert_eq!(changed["unverified_copy"], true);
    assert!(changed["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["copied"] != true));
}

#[test]
fn codex_event_only_and_mixed_content_turns_use_the_same_indices_as_preview() {
    for event_only in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut records = vec![];
        for name in ["first", "second"] {
            records
                .push(json!({"type":"event_msg","payload":{"type":"user_message","message":name}}));
            if !event_only {
                records.push(json!({"type":"response_item","payload":{"type":"message","role":"user","content":[
                    {"type":"input_text","text":name},{"type":"unknown"},{"type":"input_text","text":"after"}
                ]}}));
            }
            records.push(json!({"type":"response_item","payload":{"type":"function_call","name":"mcp__docs__search","call_id":"a","arguments":"{}"}}));
            records.push(json!({"type":"event_msg","payload":{"type":"mcp_tool_call_end","call_id":"a","invocation":{"server":"docs","tool":"search"}}}));
        }
        write(root, CODEX, &records);
        let lib = Library::new(root.into(), root.into());
        let report = lib.activity().unwrap();
        let row = &report["sessions"][0];
        let preview = lib.preview(row["row"]["key"].as_str().unwrap()).unwrap();
        assert_eq!(row["version"], preview.version);
        let hits = row["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0]["index"], if event_only { 1 } else { 2 });
        assert_eq!(hits[1]["index"], if event_only { 3 } else { 5 });
    }
}

#[test]
fn native_command_failure_suppresses_only_its_own_skill_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut records = vec![];
    let cmd = "cat /skills/review/SKILL.md";
    for code in [1, 0] {
        records.extend([
            json!({"type":"response_item","payload":{"role":"user","type":"message","content":"review"}}),
            json!({"type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"e","arguments":json!({"cmd":cmd}).to_string()}}),
            json!({"type":"event_msg","payload":{"type":"exec_command_end","call_id":"e","command":["sh","-c",cmd],"exit_code":code}}),
            json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"e","output":"irrelevant"}}),
        ]);
    }
    write(root, CODEX, &records);
    let report = Library::new(root.into(), root.into()).activity().unwrap();
    let hits = report["sessions"][0]["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["name"], "review");
    assert_eq!(hits[0]["index"], 4);
}
