//! Saved orders belong to one team, lead and workspace. They are local
//! shortcuts for manual routing, never an authorization or a task snapshot.
use super::*;

const INVALID: &str = "Invalid order: expected a saved order and its version";
const CHANGED: &str = "Order changed. Reload saved orders and review the steps.";
const TEAM: &str = "Team changed, refresh first";
const MISSING: &str = "Invalid order: a fixed member is no longer in the team";
const NAME: &str = "Invalid order: enter a name of 1 to 60 characters without control characters";

#[derive(Serialize)]
pub(super) struct Selection {
    id: Uuid,
    version: String,
}

fn canonical_id(raw: &str) -> Result<Uuid> {
    let id = Uuid::parse_str(raw).context(INVALID)?;
    ensure!(!id.is_nil() && id.to_string() == raw, INVALID);
    Ok(id)
}

impl Selection {
    fn from_request(req: &Value, version_field: &str) -> Result<Self> {
        let id = canonical_id(req["order"].as_str().context(INVALID)?)?;
        let version = req[version_field].as_str().context(INVALID)?;
        ensure!(
            version.len() == 64
                && version
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            INVALID
        );
        Ok(Self {
            id,
            version: version.into(),
        })
    }

    pub(super) fn parse(req: &Value) -> Result<Option<Self>> {
        if req.get("order").is_none() && req.get("order_version").is_none() {
            return Ok(None);
        }
        ensure!(
            matches!(req["action"].as_str(), Some("chat" | "say")),
            "Invalid order: only chat and say can use saved orders"
        );
        ensure!(
            req.get("auto").is_none_or(|v| v == false)
                && ["route", "auto_invite"].iter().all(|key| req
                    .get(key)
                    .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty)))
                && req.get("invite").is_none()
                && req.get("allow_write").is_none(),
            "Invalid order: cannot combine with a route or automatic approval"
        );
        Self::from_request(req, "order_version").map(Some)
    }

    // The caller holds the same roster lock as save and remove.
    pub(super) fn expand(&self, team: &Team) -> Result<Vec<String>> {
        let shelf = Shelf::open(team, false)?;
        let order = shelf.checked(self)?;
        ensure!(order.missing(team).is_empty(), MISSING);
        Ok(order.route)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Order {
    id: Uuid,
    scope: String,
    name: String,
    route: Vec<String>,
    updated: i64,
}

impl Order {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.is_empty()
                && self.name.trim() == self.name
                && self.name.chars().count() <= 60
                && !self.name.chars().any(char::is_control),
            NAME
        );
        ensure!(
            !self.route.is_empty(),
            "Invalid order: choose one to four steps"
        );
        bridge::check_route_syntax(&self.route)?;
        // Guest instance IDs are scoped to the chat that admitted them.
        // Require the user to choose an explicit new invitation and @N.
        ensure!(
            self.route.iter().all(|step| !step.contains(":sub")),
            "Invalid order: replace chat-specific guests with +client and @N"
        );
        Ok(())
    }

    fn missing<'a>(&'a self, team: &Team) -> Vec<&'a str> {
        let mut missing = Vec::new();
        for step in &self.route {
            if !step.starts_with(['+', '@'])
                && !team.members.contains(step)
                && !missing.contains(&step.as_str())
            {
                missing.push(step.as_str());
            }
        }
        missing
    }

    fn view(&self, team: &Team, version: &str) -> Value {
        json!({"id":self.id,"version":version,"name":self.name,"updated":self.updated,
            "route":self.route,"missing_members":self.missing(team)})
    }
}

struct Shelf {
    dir: PathBuf,
    scope: String,
}

impl Shelf {
    fn open(team: &Team, create: bool) -> Result<Self> {
        canonical_id(&team.id)?;
        let scope = digest(&("team-orders-v1", &team.id, &team.workspace, &team.lead))?;
        let mut dir = root()?;
        for part in ["orders", &team.id, &scope] {
            dir.push(part);
            ensure!(!dir.is_symlink(), "Invalid order: redirected directory");
            if create {
                private_dir(&dir)?;
            }
        }
        Ok(Self { dir, scope })
    }

    fn path(&self, id: Uuid) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    fn read(&self, id: Uuid) -> Result<(Order, String)> {
        let (file, meta) = crate::open_transcript(&self.path(id))?;
        ensure!(meta.len() <= 16 * 1024, INVALID);
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        file.take(meta.len()).read_to_end(&mut bytes)?;
        let order: Order = serde_json::from_slice(&bytes)?;
        ensure!(
            order.id == id && order.scope == self.scope && order.updated > 0,
            INVALID
        );
        order.validate()?;
        // The atomic writer checks the same raw bytes at replacement time.
        Ok((order, format!("{:x}", Sha256::digest(bytes))))
    }

    fn checked(&self, selection: &Selection) -> Result<Order> {
        let (order, version) = self
            .read(selection.id)
            .map_err(|_| anyhow::anyhow!(CHANGED))?;
        ensure!(selection.version == version, CHANGED);
        Ok(order)
    }

    fn visit(&self, mut visit: impl FnMut(Order, String)) -> Result<usize> {
        let mut unreadable = 0;
        if self.dir.try_exists()? {
            for entry in fs::read_dir(&self.dir)? {
                let Ok(entry) = entry else {
                    unreadable += 1;
                    continue;
                };
                let path = entry.path();
                if path.extension().is_none_or(|ext| ext != "json") {
                    continue;
                }
                let result = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .context(INVALID)
                    .and_then(canonical_id)
                    .and_then(|id| self.read(id));
                match result {
                    Ok((order, version)) => visit(order, version),
                    Err(_) => unreadable += 1,
                }
            }
        }
        Ok(unreadable)
    }

    fn list(&self, team: &Team) -> Result<Value> {
        let mut orders = Vec::new();
        let unreadable = self.visit(|order, version| orders.push(order.view(team, &version)))?;
        orders.sort_by(|a, b| {
            b["updated"]
                .as_i64()
                .cmp(&a["updated"].as_i64())
                .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
        });
        Ok(json!({"orders":orders,"unreadable":unreadable}))
    }

    fn save(&self, team: &Team, req: &Value) -> Result<Value> {
        let name = req["name"].as_str().context(NAME)?;
        ensure!(!name.chars().any(char::is_control), NAME);
        let route = serde_json::from_value(req["route"].clone())
            .context("Invalid order: expected a route")?;
        let now = chrono::Utc::now().timestamp_millis();
        let (id, updated, guard) = if req.get("order").is_some() || req.get("version").is_some() {
            let selection = Selection::from_request(req, "version")?;
            let old = self.checked(&selection)?;
            (
                old.id,
                now.max(old.updated.checked_add(1).context(INVALID)?),
                selection.version,
            )
        } else {
            (Uuid::new_v4(), now, "absent".into())
        };
        let order = Order {
            id,
            scope: self.scope.clone(),
            name: name.trim().into(),
            route,
            updated,
        };
        order.validate()?;
        ensure!(order.missing(team).is_empty(), MISSING);
        let mut duplicate = false;
        self.visit(|other, _| duplicate |= other.id != id && other.name == order.name)?;
        ensure!(!duplicate, "Invalid order: name already in use");
        write_file(&self.path(id), &serde_json::to_vec(&order)?, Some(&guard))?;
        Ok(order.view(team, &digest(&order)?))
    }
}

pub(super) fn run(req: &Value) -> Result<Value> {
    let action = req["action"].as_str().context(INVALID)?;
    let allowed: &[&str] = match action {
        "orders" => &[],
        "save-order" => &["name", "route", "order", "version"],
        "remove-order" => &["order", "version"],
        _ => bail!(INVALID),
    };
    ensure!(
        req.as_object()
            .is_some_and(|fields| fields
                .keys()
                .all(|k| matches!(k.as_str(), "action" | "id" | "team" | "op")
                    || allowed.contains(&k.as_str())))
            && req.get("op").is_none_or(|v| v == "teams"),
        "Invalid order: unexpected field"
    );
    let id = req["id"].as_str().context(INVALID)?;
    canonical_id(id)?;
    let _guard = (action != "orders").then(|| lock_roster(id)).transpose()?;
    let team = read_team(id)?;
    ensure!(
        req.get("team")
            .is_none_or(|expected| *expected == json!(team)),
        TEAM
    );
    let shelf = Shelf::open(&team, action == "save-order")?;
    match action {
        "orders" => {
            // Reading is available while the team runs. An atomic replacement
            // may yield either version, but never a different team's scope.
            let result = shelf.list(&team)?;
            ensure!(digest(&team)? == digest(&read_team(id)?)?, TEAM);
            Ok(result)
        }
        "save-order" => shelf.save(&team, req),
        "remove-order" => {
            let selection = Selection::from_request(req, "version")?;
            shelf.checked(&selection)?;
            fs::remove_file(shelf.path(selection.id))?;
            #[cfg(unix)]
            File::open(&shelf.dir)?.sync_all()?;
            Ok(Value::Null)
        }
        _ => bail!(INVALID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_selection_needs_both_fields_and_a_manual_chat_message() {
        let request = json!({"action":"say","order":uuid(),"order_version":"a".repeat(64),
            "auto":false,"auto_invite":[],"route":[]});
        assert!(Selection::parse(&request).unwrap().is_some());
        for extra in [
            json!({"action":"approve"}),
            json!({"action":"plan"}),
            json!({"action":"save-draft"}),
            json!({"order":null}),
            json!({"order":"../../run"}),
            json!({"order_version":null}),
            json!({"order_version":"A".repeat(64)}),
            json!({"auto_invite":["claude"]}),
            json!({"route":["+codex"]}),
            json!({"auto":true}),
            json!({"auto":1}),
            json!({"allow_write":true}),
            json!({"invite":true}),
        ] {
            let mut invalid = request.clone();
            invalid
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            assert!(Selection::parse(&invalid).is_err(), "{extra}");
        }
        for field in ["order", "order_version"] {
            let mut invalid = request.clone();
            invalid.as_object_mut().unwrap().remove(field);
            assert!(Selection::parse(&invalid).is_err());
        }
    }

    #[test]
    fn saved_routes_must_be_portable_and_report_missing_instances_once() {
        let team: Team = serde_json::from_value(json!({
            "id":uuid(),"name":"Test","workspace":"/repo","lead":"codex",
            "members":["codex:2"],"writers":[]
        }))
        .unwrap();
        let mut order = Order {
            id: Uuid::new_v4(),
            scope: "team".into(),
            name: "Test".into(),
            route: vec![],
            updated: 1,
        };
        for route in [
            json!([]),
            json!(["codex:sub1"]),
            json!(["+codex", "codex:sub2"]),
            json!(["codex:2", "@1"]),
            json!(["+codex", "@1", "@2"]),
            json!(["+claude", "@01"]),
            json!(["+codex:2"]),
            json!(["+unknown"]),
        ] {
            order.route = serde_json::from_value(route.clone()).unwrap();
            assert!(order.validate().is_err(), "{route}");
        }
        order.route = vec![
            "claude".into(),
            "+opencode".into(),
            "@2".into(),
            "claude".into(),
        ];
        order.validate().unwrap();
        assert_eq!(order.missing(&team), ["claude"]);
        order.route[0] = "codex:2".into();
        order.route[3] = "codex:2".into();
        assert!(order.missing(&team).is_empty());
    }

    #[test]
    fn repeat_saves_always_invalidate_old_versions_and_bind_the_file_to_its_scope() {
        let dir = tempfile::tempdir().unwrap();
        let mut shelf = Shelf {
            dir: dir.path().to_owned(),
            scope: "original".into(),
        };
        let team: Team = serde_json::from_value(json!({
            "id":uuid(),"name":"Not persisted","workspace":"/private","lead":"codex",
            "members":["claude"],"writers":["claude"],"roles":{"claude":"secret role"}
        }))
        .unwrap();
        let mut request = json!({"name":" Test ", "route":["claude","+codex","@2"]});
        let saved = shelf.save(&team, &request).unwrap();
        let id = canonical_id(saved["id"].as_str().unwrap()).unwrap();
        let bytes = fs::read(shelf.path(id)).unwrap();
        let record: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            record,
            json!({"scope":"original","id":id,"name":"Test","route":request["route"],"updated":saved["updated"]})
        );
        request["order"] = saved["id"].clone();
        request["version"] = saved["version"].clone();
        let changed = shelf.save(&team, &request).unwrap();
        assert_ne!(changed["version"], saved["version"]);
        assert!(shelf.save(&team, &request).is_err());
        shelf.scope = "another".into();
        assert!(shelf.read(id).is_err());
        assert_eq!(
            shelf.list(&team).unwrap(),
            json!({"orders":[],"unreadable":1})
        );
    }
}
