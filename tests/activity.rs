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
