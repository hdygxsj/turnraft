//! Bind a native lead to its last reviewed provider and API destination. Use
//! the app-server's workspace settings. Never store headers, keys or raw URLs.
use super::*;
use crate::config::codex_resume::{self, ResumeProfile};

#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub(super) struct Destination {
    stamp: String,
    // Pinned destinations combine two routes. Keep the lead component
    // separately so we can match its complete URL after the default changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lead_stamp: Option<String>,
    pub(super) origin: Option<String>,
    configured: bool,
    pub(super) pinned: bool,
    default_origin: Option<String>,
}

pub(super) struct Route {
    pub destination: Destination,
    pub provider: String,
    pub temporary: Option<ResumeProfile>,
}

pub(super) enum Selection {
    Ready(Box<Route>),
    Review(Value),
}

fn environment() -> Option<String> {
    std::env::var("OPENAI_BASE_URL").ok()
}

impl Destination {
    pub(super) fn settings(server: &mut runner::CodexServer, workspace: &Path) -> Result<Value> {
        let mut response = server
            .rpc(
                "config/read",
                json!({"cwd":workspace,"includeLayers":false}),
            )
            .map_err(|_| anyhow::anyhow!("Cannot verify the Codex destination"))?;
        let mut config = response
            .get_mut("config")
            .context("Cannot verify the Codex destination")?
            .take();
        ensure!(config.is_object(), "Cannot verify the Codex destination");
        if let Some(endpoint) = server.temporary_endpoint.as_deref() {
            Self::insert_temporary(&mut config, endpoint)?;
        }
        Ok(config)
    }

    // config/read returns the workspace default, excluding thread overrides.
    // Reject a concurrent change to that provider instead of merging settings.
    fn insert_temporary(config: &mut Value, endpoint: &str) -> Result<()> {
        ensure!(
            config["model_provider"] != "turnraft"
                && (config["model_providers"].is_object() || config["model_providers"].is_null())
                && config["model_providers"]["turnraft"].is_null(),
            "Codex destination changed during this turn"
        );
        config["model_providers"]["turnraft"] = json!({"base_url":endpoint});
        Ok(())
    }

    pub(super) fn check(
        config: &Value,
        pinned: Option<&str>,
        previous: Option<&Self>,
    ) -> Result<Self> {
        Ok(Self::resolve(config, environment().as_deref(), pinned, previous)?.0)
    }

    pub(super) fn select(
        mut config: Value,
        pinned: Option<&str>,
        job: &Job,
        action: &Action,
        auto: bool,
        confirmation: Option<&str>,
    ) -> Result<Selection> {
        let old = job.codex.as_ref().and_then(|c| c.destination.as_ref());
        let env = environment();
        if pinned == Some("turnraft") && config["model_providers"]["turnraft"].is_null() {
            let previous = old.context(
                "Codex thread provider unavailable. Restore its configuration before continuing.",
            )?;
            let (default, _) = Self::from_config(&config, env.as_deref())?;
            let scope = Self::scope(job, action, auto, &default.stamp)?;
            let mut choices = vec![];
            for profile in codex_resume::profiles()? {
                if !previous.matches(profile.endpoint(), &default)? {
                    continue;
                }
                let token = digest(&("temporary-profile-v1", &scope, profile.revision()?))?;
                if confirmation == Some(&token) {
                    Self::insert_temporary(&mut config, profile.endpoint())?;
                    let (destination, provider) =
                        Self::resolve(&config, env.as_deref(), pinned, old)?;
                    return Ok(Selection::Ready(Box::new(Route {
                        destination,
                        provider,
                        temporary: Some(profile),
                    })));
                }
                choices.push(profile.choice(&token));
            }
            ensure!(
                !choices.is_empty(),
                "Codex thread provider unavailable. Restore its configuration before continuing."
            );
            return Ok(Selection::Review(
                json!({"state":"destination_review","destination_review":{
                    "temporary_profiles":choices,"current":previous.origin,"default_origin":default.origin,
                    "pinned":true,"expired":confirmation.is_some()
                }}),
            ));
        }
        let (destination, provider) = Self::resolve(&config, env.as_deref(), pinned, old)?;
        if let Some(review) = destination.review(old, job, action, auto, confirmation)? {
            return Ok(Selection::Review(review));
        }
        Ok(Selection::Ready(Box::new(Route {
            destination,
            provider,
            temporary: None,
        })))
    }

    fn matches(&self, endpoint: &str, default: &Self) -> Result<bool> {
        let candidate = Self::for_provider(
            &json!({"model_providers":{"turnraft":{"base_url":endpoint}}}),
            None,
            "turnraft",
        )?
        .0;
        if !self.configured || self.origin != candidate.origin {
            return Ok(false);
        }
        if !self.pinned {
            return Ok(self.stamp == candidate.stamp);
        }
        if let Some(lead) = &self.lead_stamp {
            return Ok(*lead == candidate.stamp);
        }
        // 0.44 only recorded a combined stamp. It can still prove an exact
        // match when the default provider hasn't changed since then.
        Ok(self.stamp == digest(&("pinned", &candidate.stamp, &default.stamp))?)
    }

    // A resumed native thread keeps its own provider. Standalone Codex members
    // run against the workspace default, which can differ from the lead.
    fn resolve(
        config: &Value,
        env: Option<&str>,
        pinned: Option<&str>,
        previous: Option<&Self>,
    ) -> Result<(Self, String)> {
        let (default, active) = Self::from_config(config, env)?;
        let Some(id) = pinned.filter(|id| *id != active) else {
            return Ok((default, active));
        };
        if (previous.is_some_and(|old| old.configured) || id == "turnraft")
            && !config["model_providers"][id].is_object()
        {
            bail!(
                "Codex thread provider unavailable. Restore its configuration before continuing."
            );
        }
        let (mut lead, provider) = Self::for_provider(config, env, id)?;
        lead.pinned = true;
        lead.lead_stamp = Some(lead.stamp.clone());
        lead.stamp = digest(&("pinned", &lead.stamp, &default.stamp))?;
        lead.default_origin = default.origin;
        Ok((lead, provider))
    }

    pub(super) fn workspace_default(config: &Value) -> Result<(Self, String)> {
        Self::from_config(config, environment().as_deref())
    }

    fn from_config(config: &Value, env: Option<&str>) -> Result<(Self, String)> {
        const ERROR: &str = "Cannot verify the Codex destination";
        ensure!(config.is_object(), ERROR);
        let provider = match &config["model_provider"] {
            Value::Null => "openai",
            v => v.as_str().filter(|s| !s.trim().is_empty()).context(ERROR)?,
        };
        Self::for_provider(config, env, provider)
    }

    fn for_provider(config: &Value, env: Option<&str>, provider: &str) -> Result<(Self, String)> {
        const ERROR: &str = "Cannot verify the Codex destination";
        ensure!(!provider.trim().is_empty(), ERROR);
        let built_in = provider == "openai";
        let custom = &config["model_providers"][provider];
        let url = custom["base_url"].as_str();
        let openai = built_in
            .then(|| config["openai_base_url"].as_str())
            .flatten();
        let env = env.filter(|s| built_in && !s.is_empty());
        let chatgpt = config["chatgpt_base_url"]
            .as_str()
            .filter(|s| built_in && s.trim_end_matches('/') != "https://chatgpt.com/backend-api");
        let stamp = digest(&(provider, url, openai, env, chatgpt))?;
        let origin = url
            .or(openai)
            .or(env)
            .or(chatgpt)
            .map(|address| {
                let parsed = url::Url::parse(address).ok().context(ERROR)?;
                ensure!(
                    matches!(parsed.scheme(), "http" | "https") && parsed.has_host(),
                    ERROR
                );
                Ok::<_, anyhow::Error>(parsed.origin().ascii_serialization())
            })
            .transpose()?;
        Ok((
            Self {
                stamp,
                lead_stamp: None,
                origin,
                configured: custom.is_object(),
                pinned: false,
                default_origin: None,
            },
            provider.to_owned(),
        ))
    }

    fn scope(job: &Job, action: &Action, auto: bool, stamp: &str) -> Result<String> {
        let task = match action {
            Action::FollowUp {
                text,
                parallel: Some(batch),
                ..
            } => {
                return digest(&("parallel-v1", job, job.desktop_stamp(), text, batch, stamp));
            }
            Action::FollowUp {
                text,
                route,
                order: Some(order),
                ..
            } => {
                return digest(&(
                    "saved-order-v1",
                    job,
                    job.desktop_stamp(),
                    text,
                    order,
                    route,
                    auto,
                    stamp,
                ));
            }
            Action::FollowUp {
                text,
                route,
                auto_invite,
                ..
            } if !auto_invite.is_empty() => {
                return digest(&(
                    "auto-invite-v1",
                    job,
                    job.desktop_stamp(),
                    text,
                    route,
                    auto,
                    auto_invite,
                    stamp,
                ));
            }
            Action::FollowUp { text, route, .. } if !route.is_empty() => {
                return digest(&(
                    "routed-message-v1",
                    job,
                    job.desktop_stamp(),
                    text,
                    route,
                    auto,
                    stamp,
                ));
            }
            Action::FollowUp { text, .. } => Some(text),
            Action::Approve {
                write_once: true,
                invite,
                allow_write,
                share_reports,
                task_override,
            } => {
                return digest(&(
                    "guest-write-once-v1",
                    job,
                    job.desktop_stamp(),
                    invite,
                    allow_write,
                    share_reports,
                    task_override,
                    stamp,
                ));
            }
            Action::Approve {
                invite,
                allow_write,
                share_reports,
                task_override: Some(task),
                ..
            } => {
                return digest(&(
                    "edited-task-v1",
                    job,
                    job.desktop_stamp(),
                    invite,
                    allow_write,
                    share_reports,
                    task,
                    stamp,
                ));
            }
            Action::Approve {
                invite,
                allow_write,
                share_reports,
                ..
            } if !share_reports.is_empty() => {
                return digest(&(
                    "share-reports-v1",
                    job,
                    job.desktop_stamp(),
                    invite,
                    allow_write,
                    share_reports,
                    stamp,
                ));
            }
            Action::Approve {
                invite: true,
                allow_write,
                ..
            } => {
                return digest(&("guest-v1", job, job.desktop_stamp(), allow_write, stamp));
            }
            Action::Approve { .. } => None,
            Action::Summarize => return digest(&("summary-v1", job, job.desktop_stamp(), stamp)),
            _ => bail!("Invalid Codex destination review"),
        };
        digest(&(
            "destination-v1",
            job,
            job.desktop_stamp(),
            task,
            auto,
            stamp,
        ))
    }

    // Bind confirmation to the exact operation. Changing the draft, roster,
    // auto-approval, run version or destination invalidates the previous review.
    fn review(
        &self,
        old: Option<&Self>,
        job: &Job,
        action: &Action,
        auto: bool,
        confirmation: Option<&str>,
    ) -> Result<Option<Value>> {
        if matches!(action, Action::Start { .. }) || old == Some(self) {
            ensure!(confirmation.is_none(), "Codex destination review expired");
            return Ok(None);
        }
        let token = Self::scope(job, action, auto, &self.stamp)?;
        if confirmation == Some(&token) {
            return Ok(None);
        }
        Ok(Some(json!({
            "state":"destination_review",
            "destination_review":{
                "previous":old.and_then(|v|v.origin.as_deref()),
                "unknown_previous":old.is_none(),
                "current":self.origin,
                "pinned":self.pinned,
                "default_origin":self.default_origin,
                "token":token,
                "expired":confirmation.is_some()
            }
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending_job() -> Job {
        serde_json::from_value(json!({
            "id":"run","task":"review","state":"review","created":1,"current":"codex",
            "team":{"id":"team","workspace":"/test","name":"team","lead":"codex",
                "members":["codex:2","codex:3"],"writers":[]},
            "assignments":[],"results":[],"summary":"","error":"",
            "chat":{"auto":false,"events":[
                {"type":"user","text":"review"},
                {"type":"delegate","call":1,"to":"codex:2","task":"check"},
                {"type":"report","call":1,"from":"codex:2","text":"abcabc"},
                {"type":"delegate","call":2,"to":"codex:3","task":"test"},
                {"type":"report","call":2,"from":"codex:3","text":"abc"},
                {"type":"delegate","call":3,"to":"codex:2","task":"follow up"}
            ]}
        }))
        .unwrap()
    }

    #[test]
    fn a_saved_order_confirmation_binds_identity_version_and_expanded_steps() {
        let job = pending_job();
        let scope = |selection: Value, step: &str| {
            let action = Action::FollowUp {
                parallel: None,
                text: "inspect".into(),
                team: None,
                route: vec![step.into()],
                order: orders::Selection::parse(&selection).unwrap(),
                auto_invite: Default::default(),
            };
            Destination::scope(&job, &action, false, "endpoint").unwrap()
        };
        let id = uuid();
        let original = json!({"action":"say", "order":id, "order_version":"a".repeat(64)});
        let token = scope(original.clone(), "+codex");
        assert_ne!(token, scope(original, "+claude"));
        for selection in [
            json!({"action":"say"}),
            json!({"action":"say", "order":uuid(), "order_version":"a".repeat(64)}),
            json!({"action":"say", "order":id, "order_version":"b".repeat(64)}),
        ] {
            assert_ne!(token, scope(selection, "+codex"));
        }
    }

    #[test]
    fn parallel_review_confirmation_only_covers_the_exact_message_and_targets() {
        let job = pending_job();
        let scope = |text: &str, targets: Value, endpoint: &str| {
            let action = Action::FollowUp {
                parallel: bridge::Parallel::parse(&json!({"action":"say","parallel":targets}))
                    .unwrap(),
                text: text.into(),
                team: None,
                route: vec![],
                order: None,
                auto_invite: Default::default(),
            };
            Destination::scope(&job, &action, false, endpoint).unwrap()
        };
        let selected = json!(["codex:2", "+codex", "+claude"]);
        let token = scope("review", selected.clone(), "a");
        assert_ne!(token, scope("edit", selected.clone(), "a"));
        assert_ne!(token, scope("review", selected, "b"));
        for changed in [
            json!([]),
            json!(["codex:2", "+codex"]),
            json!(["codex:2", "+codex", "+codex"]),
            json!(["+codex", "codex:2", "+claude"]),
        ] {
            assert_ne!(token, scope("review", changed, "a"));
        }
    }

    #[test]
    fn candidate_review_confirmation_binds_mode_multiplicity_and_limit() {
        let job = pending_job();
        let scope = |mut req: Value| {
            req["action"] = json!("say");
            let action = Action::FollowUp {
                parallel: bridge::Parallel::parse(&req).unwrap(),
                text: "review".into(),
                team: None,
                route: vec![],
                order: None,
                auto_invite: Default::default(),
            };
            Destination::scope(&job, &action, false, "endpoint").unwrap()
        };
        let pool = json!(["codex:2", "+codex", "+codex"]);
        let token = scope(json!({"choose_from":pool,"max_reviewers":2}));
        for changed in [
            json!({"parallel":pool}),
            json!({"choose_from":pool}),
            json!({"choose_from":pool,"max_reviewers":1}),
            json!({"choose_from":["codex:2","+codex"],"max_reviewers":2}),
            json!({"choose_from":["codex:2","+claude","+codex"],"max_reviewers":2}),
        ] {
            assert_ne!(token, scope(changed));
        }
    }

    #[test]
    fn each_message_binds_the_full_invitation_list_including_duplicates() {
        let job = pending_job();
        let scope = |text: &str, clients: Value| {
            let auto_invite =
                bridge::AutoInvite::parse(&json!({"action":"say","auto_invite":clients})).unwrap();
            let action = Action::FollowUp {
                parallel: None,
                text: text.into(),
                team: None,
                route: vec![],
                order: None,
                auto_invite,
            };
            Destination::scope(&job, &action, false, "endpoint").unwrap()
        };
        let clients = json!(["codex", "claude", "codex"]);
        let original = scope("inspect", clients.clone());
        assert_ne!(original, scope("audit", clients));
        for changed in [
            json!([]),
            json!(["codex", "claude"]),
            json!(["codex", "codex", "claude"]),
            json!(["codex", "opencode", "codex"]),
        ] {
            assert_ne!(original, scope("inspect", changed));
        }
    }

    #[test]
    fn write_once_review_cannot_be_exchanged_for_read_only_or_roster_write() {
        let job = pending_job();
        let token = |once, full, edit: Option<&str>, items: Value| {
            let request = json!({"action":"approve","share_reports":items});
            let action = Action::Approve {
                invite: true,
                write_once: once,
                allow_write: full,
                share_reports: bridge::read_report_selections(&request).unwrap(),
                task_override: edit.map(str::to_owned),
            };
            Destination::scope(&job, &action, false, "endpoint").unwrap()
        };
        for task in [None, Some("edited")] {
            for reports in [
                json!([]),
                json!([1, 2]),
                json!([{"call":1,"start":0,"end":3}]),
            ] {
                let reviewed = token(true, false, task, reports.clone());
                assert_ne!(reviewed, token(false, false, task, reports.clone()));
                assert_ne!(reviewed, token(false, true, task, reports.clone()));
                assert_ne!(reviewed, token(true, false, Some("another task"), reports));
                assert_ne!(reviewed, token(true, false, task, json!([2, 1])));
            }
        }
    }

    #[test]
    fn report_approval_binds_the_order_and_exact_ranges_even_for_identical_text() {
        let job = pending_job();
        let scope = |items: Value, edit: Option<&str>| {
            let request = json!({"action":"approve", "share_reports":items});
            let selections = bridge::read_report_selections(&request).unwrap();
            job.approve_reports(&selections).unwrap();
            let action = Action::Approve {
                invite: false,
                allow_write: false,
                write_once: false,
                share_reports: selections,
                task_override: edit.map(str::to_owned),
            };
            Destination::scope(&job, &action, false, "endpoint").unwrap()
        };
        let first = json!({"call":1,"start":0,"end":3});
        let last = json!({"call":1,"start":3,"end":6});
        for edit in [None, Some("revised")] {
            let original = scope(json!([first, 2]), edit);
            for changed in [
                json!([last, 2]),
                json!([2, first]),
                json!([1, 2]),
                json!([first]),
            ] {
                assert_ne!(scope(changed, edit), original);
            }
            assert_ne!(scope(json!([first, 2]), Some("other task")), original);
        }
    }

    #[test]
    fn only_origin_is_disclosed_and_paths_are_bound() {
        let config = |path: &str, token: &str| json!({"model_provider":"demo","model_providers":{"demo":{"base_url":format!("https://user:password@chat.example:8080/{path}?key=secret"),"experimental_bearer_token":token}}});
        let dest = |path: &str, token: &str| {
            Destination::from_config(&config(path, token), None)
                .unwrap()
                .0
        };
        let a = dest("private-route", "first-key");
        assert_eq!(a.origin.as_deref(), Some("https://chat.example:8080"));
        assert_eq!(a, dest("private-route", "second-key"));
        assert_ne!(a, dest("other", "first-key"));
        let raw = serde_json::to_string(&a).unwrap();
        for marker in ["private-route", "user", "password", "secret", "first-key"] {
            assert!(!raw.contains(marker));
        }
    }

    #[test]
    fn default_configuration_tracks_overrides_and_ignores_model_changes() {
        let dest = |config: Value, env| Destination::from_config(&config, env).unwrap().0;
        let first = dest(json!({}), None);
        assert_eq!(
            first,
            dest(json!({"model":"different","model_provider":"openai"}), None)
        );
        assert_ne!(first, dest(json!({}), Some("https://other.example/v1")));
        assert_ne!(
            first,
            dest(json!({"openai_base_url":"https://other.example/v1"}), None)
        );
        assert_ne!(
            first,
            dest(json!({"chatgpt_base_url":"https://other.example"}), None)
        );
        assert_ne!(first, dest(json!({"model_provider":"other"}), None));
        assert!(Destination::from_config(&Value::Null, None).is_err());
        assert!(Destination::from_config(&json!({"openai_base_url":"file:///tmp"}), None).is_err());
    }

    #[test]
    fn temporary_profile_matches_exact_route_including_legacy_pinned_records() {
        let endpoint = "https://host.example/old/v1";
        let mut config = json!({"model_provider":"demo","model_providers":{"demo":{"base_url":"https://other.example/v1"}}});
        let default = Destination::from_config(&config, None).unwrap().0;
        Destination::insert_temporary(&mut config, endpoint).unwrap();
        assert!(Destination::insert_temporary(&mut config, "https://other.example/v1").is_err());
        let mut pinned = Destination::resolve(&config, None, Some("turnraft"), None)
            .unwrap()
            .0;
        let changed = Destination::from_config(&json!({}), None).unwrap().0;
        assert!(pinned.matches(endpoint, &changed).unwrap());
        assert!(!pinned
            .matches("https://host.example/new/v1", &default)
            .unwrap());
        pinned.lead_stamp = None;
        let legacy = serde_json::to_value(&pinned).unwrap();
        assert!(legacy.get("lead_stamp").is_none());
        assert!(pinned.matches(endpoint, &default).unwrap());
        assert!(!pinned.matches(endpoint, &changed).unwrap());
        assert!(!pinned
            .matches("https://host.example/new/v1", &default)
            .unwrap());
    }

    #[test]
    fn temporary_profile_never_overwrites_an_existing_provider() {
        for mut config in [
            json!({"model_provider":"turnraft"}),
            json!({"model_providers":{"turnraft":{"name":"current"}}}),
            json!({"model_providers":true}),
        ] {
            let original = config.clone();
            assert!(Destination::insert_temporary(&mut config, "https://host.example/v1").is_err());
            assert_eq!(original, config);
        }
    }
}
