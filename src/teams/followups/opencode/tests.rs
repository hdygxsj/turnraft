use super::*;
use rusqlite::Connection;

const ID: &str = "ses_2be93f507001VYthvOF2tUqv7F";

fn fixture() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE session_v2(id PRIMARY KEY,directory,project_id,time_created,time_busy,time_idle,parent_id,workspace_id,fork_session_id,time_archived,revert,model);
        CREATE TABLE session_message(id PRIMARY KEY,session_id,type,seq,data);
        CREATE TABLE session_part(message_id,session_id,ordinal,type,data);").unwrap();
    db.execute(
        "INSERT INTO session_v2 VALUES(?1,'/workspace','project',1,1,2,NULL,NULL,NULL,NULL,NULL,NULL)",
        [ID],
    )
    .unwrap();
    turn(&db, 0, "assignment", "report");
    db
}

fn turn(db: &Connection, n: i64, task: &str, reply: &str) {
    let add = |i: i64, kind: &str, data: Value| {
        let id = n * 10 + i;
        db.execute(
            "INSERT INTO session_message VALUES(?1,?2,?3,?4,?5)",
            params![format!("m{id}"), ID, kind, id, data.to_string()],
        )
        .unwrap();
    };
    if n > 0 {
        add(0, "agent-switched", json!({"agent":"new"}));
    }
    add(1, "user", json!({"text":task}));
    add(2, "assistant", json!({"finish":"tool-calls"}));
    add(
        3,
        "assistant",
        json!({"finish":"stop","time":{"completed":3}}),
    );
    add(4, "idle", json!({"outcome":"succeeded"}));
    for (i, ordinal, kind, text) in [
        (2, 1, "text", "Checking..."),
        (2, 2, "tool", "hidden command"),
        (3, 1, "reasoning", "hidden reasoning"),
        (3, 2, "text", reply),
    ] {
        db.execute(
            "INSERT INTO session_part VALUES(?1,?2,?3,?4,?5)",
            params![
                format!("m{}", n * 10 + i),
                ID,
                ordinal,
                kind,
                json!({"type":kind,"text":text}).to_string()
            ],
        )
        .unwrap();
    }
}

fn page(db: &Connection, before: Option<usize>) -> Result<Snapshot> {
    read_stopped(db, before, &Stops::new())
}

fn read_stopped(db: &Connection, before: Option<usize>, stops: &Stops) -> Result<Snapshot> {
    read_db(
        db,
        Path::new("/workspace"),
        &OpenCodeLink {
            id: ID.into(),
            write: false,
        },
        "opencode:2",
        Some(("assignment", "report")),
        before,
        stops,
    )
}

#[test]
fn separates_tools_progress_and_incomplete_turns_and_pages_backwards() {
    let db = fixture();
    let first = page(&db, None).unwrap();
    assert_eq!(first.page.total, 0);
    for n in 1..=12 {
        turn(&db, n, "follow up", &format!("answer {n}"));
    }
    let later = page(&db, None).unwrap();
    assert_eq!(later.origin, first.origin);
    assert_ne!(later.revision, first.revision);
    assert_eq!(later.page.total, 12);
    assert_eq!(later.page.turns.len(), 10);
    assert_eq!(later.page.turns[0].number, 3);
    let earlier = page(&db, Some(3)).unwrap();
    assert_eq!(earlier.page.turns.len(), 2);
    assert_eq!(
        earlier.page.turns[0].messages,
        json!([
        {"type":"user","text":"follow up"},{"type":"reply","text":"answer 1"}])
        .as_array()
        .unwrap()
        .clone()
    );
    db.execute("DELETE FROM session_message WHERE id='m124'", [])
        .unwrap();
    let active = page(&db, None).unwrap();
    assert!(active.page.busy);
    assert_eq!(active.page.total, 11);
    db.execute(
        "INSERT INTO session_message VALUES ('m124',?1,'idle',124,?2)",
        params![ID, r#"{"outcome":"failed"}"#],
    )
    .unwrap();
    let interrupted = page(&db, None).unwrap();
    let last = interrupted.page.turns.back().unwrap();
    assert!(last.aborted);
    assert_eq!(last.messages.len(), 1);
}

#[test]
fn original_tool_changes_invalidate_links_and_replaced_or_archived_threads_fail() {
    let db = fixture();
    let first = page(&db, None).unwrap();
    db.execute(
        "UPDATE session_part SET data=?1 WHERE type='tool'",
        [r#"{"type":"tool","text":"edited"}"#],
    )
    .unwrap();
    assert_ne!(page(&db, None).unwrap().origin, first.origin);
    for patch in [
        "directory='/other'",
        "workspace_id='remote'",
        "parent_id='nested'",
        "time_archived=1",
        "fork_session_id='another'",
        "revert='{}'",
    ] {
        let db = fixture();
        db.execute(&format!("UPDATE session_v2 SET {patch}"), [])
            .unwrap();
        assert!(page(&db, None).is_err());
    }
    db.execute(
        "UPDATE session_part SET data=?1 WHERE message_id='m3' AND type='text'",
        [r#"{"type":"text","text":"different"}"#],
    )
    .unwrap();
    assert!(page(&db, None).is_err());
}

#[test]
fn legacy_session_requires_matching_directory_and_a_finished_assistant_message() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE session(id PRIMARY KEY,directory,project_id,time_created,parent_id,workspace_id,time_archived,revert);
       CREATE TABLE message(id PRIMARY KEY,session_id,time_created,data);
       CREATE TABLE part(id PRIMARY KEY,message_id,session_id,data);").unwrap();
    db.execute(
        "INSERT INTO session VALUES(?1,'/workspace','project',1,NULL,NULL,NULL,NULL)",
        [ID],
    )
    .unwrap();
    for (n, text) in ["assignment", "report", "later", "answer"]
        .into_iter()
        .enumerate()
    {
        let data = if n % 2 == 0 {
            json!({"role":"user"})
        } else {
            json!({"role":"assistant","path":{"cwd":"/workspace"},"time":{"completed":n},"finish":"stop"})
        };
        db.execute(
            "INSERT INTO message VALUES (?1,?2,?3,?4)",
            params![n.to_string(), ID, n, data.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO part VALUES (?1,?1,?2,?3)",
            params![
                n.to_string(),
                ID,
                json!({"type":"text","text":text}).to_string()
            ],
        )
        .unwrap();
    }
    let snapshot = page(&db, None).unwrap();
    assert!(!snapshot.v2);
    assert_eq!(snapshot.page.turns[0].messages[1]["text"], "answer");
    db.execute(
        "UPDATE message SET data=?1 WHERE id='3'",
        [r#"{"role":"assistant","path":{"cwd":"/workspace"}}"#],
    )
    .unwrap();
    let pending = page(&db, None).unwrap().page;
    assert!(pending.busy && pending.turns.is_empty());
    db.execute(
        "UPDATE message SET data=?1 WHERE id='3'",
        [r#"{"role":"assistant","path":{"cwd":"/other"}}"#],
    )
    .unwrap();
    assert!(page(&db, None).is_err());
}

#[test]
fn only_a_matching_stop_unblocks_the_tail_and_preserves_paging() {
    let db = fixture();
    let initial = page(&db, None).unwrap();
    turn(&db, 1, "stopped request", "partial text");
    db.execute_batch(r#"UPDATE session_v2 SET time_busy=5;
        DELETE FROM session_message WHERE id='m14';
        UPDATE session_message SET data='{"agent":"role","finish":"error","error":{"type":"aborted"},"time":{"completed":5}}' WHERE id='m13';"#).unwrap();
    let pending = page(&db, None).unwrap();
    assert_eq!(pending.prefix, initial.revision);
    assert!(pending.page.busy && !pending.after_stop);
    assert!(pending.pending.unwrap().native_abort);
    let stops = Stops::from([(pending.revision, pending.clock)]);
    let recovered = read_stopped(&db, None, &stops).unwrap();
    assert!(recovered.after_stop && !recovered.page.busy);
    let last = recovered.page.turns.back().unwrap();
    assert!(last.aborted);
    assert_eq!(last.messages.len(), 1);
    assert_eq!(last.messages[0]["text"], "stopped request");
    db.execute_batch("UPDATE session_v2 SET time_busy=6")
        .unwrap();
    assert!(read_stopped(&db, None, &stops).unwrap().page.busy);
    db.execute_batch("UPDATE session_v2 SET time_busy=5;
        UPDATE session_part SET data=json_set(data,'$.text','changed') WHERE message_id='m13' AND type='text'").unwrap();
    assert!(read_stopped(&db, None, &stops).unwrap().page.busy);
    db.execute_batch("UPDATE session_part SET data=json_set(data,'$.text','partial text') WHERE message_id='m13' AND type='text';
        UPDATE session_v2 SET time_idle=7").unwrap();
    turn(&db, 2, "new request", "new answer");
    assert!(page(&db, None).is_err());
    let next = read_stopped(&db, None, &stops).unwrap();
    assert_eq!(next.page.total, 2);
    assert!(!next.after_stop && !next.page.busy);
    assert_eq!(next.page.turns[1].messages[1]["text"], "new answer");
    let older = read_stopped(&db, Some(2), &stops).unwrap();
    assert_eq!(older.page.turns.len(), 1);
    assert!(older.page.turns[0].aborted);
}

#[test]
fn unverified_turns_with_a_different_role_or_active_tool_cannot_be_reopened() {
    let db = fixture();
    turn(&db, 1, "interrupted", "partial reply");
    db.execute_batch(r#"DELETE FROM session_message WHERE id='m14';
        UPDATE session_message SET data=json_set(data,'$.agent','role') WHERE id IN ('m12','m13');
        UPDATE session_part SET data=json_set(data,'$.state.status','running') WHERE type='tool' AND message_id='m12';
        UPDATE session_message SET data='{"agent":"role"}' WHERE id='m13';"#).unwrap();
    let tail = || page(&db, None).unwrap().pending.unwrap();
    assert!(!tail().matches_stop("role", "interrupted"));
    db.execute_batch("UPDATE session_part SET data=json_set(data,'$.state.status','completed') WHERE type='tool' AND message_id='m12'").unwrap();
    assert!(tail().matches_stop("role", "interrupted"));
    assert!(!tail().native_abort);
    assert!(!tail().matches_stop("other", "interrupted"));
    assert!(!tail().matches_stop("role", "another prompt"));
    db.execute_batch(
        "UPDATE session_message SET data=json_set(data,'$.agent','other') WHERE id='m12'",
    )
    .unwrap();
    assert!(!tail().matches_stop("role", "interrupted"));
    assert!(!tail().matches_stop("other", "interrupted"));
}
