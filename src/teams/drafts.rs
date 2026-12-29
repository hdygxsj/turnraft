//! Explicit local snapshots. Drafts never enter a Job, bridge request or
//! model prompt. Only the user can copy one back to a matching composer.
use super::*;

const CHANGED: &str = "Draft changed. Reopen drafts before editing.";
const TARGET: &str = "Draft recipient or workspace changed";
const INVALID: &str = "Invalid saved draft";
const LIMIT: usize = 32 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    team: String,
    workspace: PathBuf,
    lead: String,
    run: Option<String>,
    call: Option<usize>,
    member: Option<String>,
    thread: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    target: Target,
    name: String,
    text: String,
    // A route is unsent content, not part of the draft's stable storage key.
    // Omit empty routes so older draft versions still match.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    route: Vec<String>,
    updated: i64,
    nonce: Uuid,
}

impl Target {
    fn resolve(team: &Team, run: Option<String>, call: Option<usize>) -> Result<Self> {
        let mut target = Self {
            team: team.id.clone(),
            workspace: team.workspace.clone(),
            lead: team.lead.clone(),
            run,
            call,
            member: None,
            thread: None,
        };
        let Some(id) = &target.run else {
            ensure!(call.is_none(), TARGET);
            return Ok(target);
        };
        let job = read_job(id)?;
        let chat = job.chat.as_ref().context(TARGET)?;
        ensure!(
            job.team.id == team.id
                && job.team.lead == team.lead
                && job.team.workspace == team.workspace,
            TARGET
        );
        if let Some(n) = call {
            let (member, _) = job.assignment(n)?;
            job.check_member_resume(n)?;
            ensure!(n > 0 && job.member_allowed(team, member, false), TARGET);
            let thread = match member.split(':').next() {
                Some("codex") => chat.codex_threads.get(&n).map(Uuid::to_string),
                Some("claude") => chat.claude_threads.get(&n).map(|l| l.id.to_string()),
                Some("opencode") => chat.opencode_threads.get(&n).map(|l| l.id.clone()),
                _ => None,
            }
            .context(TARGET)?;
            target.member = Some(member.to_owned());
            target.thread = Some(thread);
        }
        Ok(target)
    }
}

impl Draft {
    fn read(path: &Path, id: &str) -> Result<Self> {
        let meta = path.symlink_metadata()?;
        ensure!(meta.is_file() && meta.len() <= 256 * 1024, INVALID);
        let draft: Self = serde_json::from_slice(&fs::read(path)?).context(INVALID)?;
        bridge::check_route_syntax(&draft.route).context(INVALID)?;
        ensure!(
            digest(&draft.target)? == id
                && (draft.route.is_empty() || draft.target.call.is_none())
                && !draft.text.trim().is_empty()
                && draft.text.len() <= LIMIT,
            INVALID
        );
        Ok(draft)
    }

    fn view(&self, id: &str, include_text: bool) -> Result<Value> {
        let mut data = json!({"id":id,"target":self.target,"name":self.name,"updated":self.updated,"version":digest(self)?});
        if include_text {
            data["text"] = json!(self.text);
            if !self.route.is_empty() {
                data["route"] = json!(self.route);
            }
        }
        Ok(data)
    }
}

fn path(dir: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        INVALID
    );
    Ok(dir.join(format!("{id}.json")))
}

pub(super) fn run(req: &Value) -> Result<Value> {
    let home = root()?;
    let dir = home.join("drafts");
    ensure!(!dir.is_symlink(), INVALID);
    if req["action"] == "drafts" {
        let mut drafts = Vec::new();
        let mut unreadable = 0;
        if dir.try_exists()? {
            for entry in fs::read_dir(&dir)? {
                let p = entry?.path();
                if p.extension().is_none_or(|ext| ext != "json") {
                    continue;
                }
                let Some(id) = p.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                match Draft::read(&p, id) {
                    Ok(draft) => drafts.push(draft.view(id, req["text"] == true)?),
                    Err(_) => unreadable += 1,
                }
            }
        }
        drafts.sort_by_key(|v| std::cmp::Reverse(v["updated"].as_i64()));
        return Ok(json!({"drafts":drafts,"unreadable":unreadable}));
    }
    let id = req["id"].as_str().context(INVALID)?;
    let _guard = acquire(home.join("drafts.lock")).context("Drafts are busy")?;
    let check = |p: &Path, id: &str| -> Result<()> {
        let draft = Draft::read(p, id)?;
        ensure!(req["version"] == digest(&draft)?, CHANGED);
        Ok(())
    };
    if req["action"] == "remove-draft" {
        let p = path(&dir, id)?;
        check(&p, id)?;
        fs::remove_file(&p)?;
        return Ok(Value::Null);
    }
    let text = req["text"].as_str().context(INVALID)?;
    ensure!(
        !text.trim().is_empty() && text.len() <= LIMIT,
        "Enter a draft up to 32 KiB"
    );
    let team = read_team(id)?;
    let target = Target::resolve(
        &team,
        serde_json::from_value(req["run"].clone())?,
        serde_json::from_value(req["call"].clone())?,
    )?;
    if let Some(expected) = req.get("target") {
        ensure!(json!(target) == *expected, TARGET);
    }
    let route: Vec<String> = req
        .get("route")
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .context(INVALID)?
        .unwrap_or_default();
    ensure!(route.is_empty() || target.call.is_none(), TARGET);
    // Saving local work requires no installed client. Live membership and
    // capacity are checked when the draft is restored and again on send.
    bridge::check_route_syntax(&route)?;
    let key = digest(&target)?;
    let p = path(&dir, &key)?;
    if p.try_exists()? {
        check(&p, &key)?;
    } else {
        ensure!(req["version"].is_null() && !p.is_symlink(), CHANGED);
    }
    let draft = Draft {
        target,
        name: team.name,
        text: text.to_owned(),
        route,
        updated: chrono::Utc::now().timestamp_millis(),
        nonce: Uuid::new_v4(),
    };
    save(&p, &draft)?;
    draft.view(&key, false)
}
