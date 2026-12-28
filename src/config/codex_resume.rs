//! A saved Codex profile can supply a missing Turnraft provider for one
//! app-server connection. This object must never be serialized into a job.
use super::*;

pub(crate) struct ResumeProfile(Stored);

pub(crate) fn profiles() -> Result<Vec<ResumeProfile>> {
    candidates(&Config::local("codex".into())?)
}

fn candidates(config: &Config) -> Result<Vec<ResumeProfile>> {
    // Listing choices must not reconcile or discard an interrupted backup.
    let _guard = config.acquire()?;
    Ok(config
        .load_state()?
        .profiles
        .into_iter()
        .filter(|s| validate("codex", &s.profile, &s.secret).is_ok())
        .map(ResumeProfile)
        .collect())
}

impl ResumeProfile {
    pub(crate) fn endpoint(&self) -> &str {
        &self.0.profile.endpoint
    }
    pub(crate) fn model(&self) -> &str {
        &self.0.profile.model
    }
    pub(crate) fn revision(&self) -> Result<String> {
        Ok(digest(Some(&serde_json::to_string(&self.0)?)))
    }
    pub(crate) fn choice(&self, token: &str) -> Value {
        json!({"name":self.0.profile.name,"model":self.model(),"token":token})
    }
    // Do not forward unrelated settings, use the credential only over stdin.
    pub(crate) fn attach(self, params: &mut Value) {
        let p = self.0.profile;
        params["model"] = json!(p.model);
        params["config"] = json!({"model_providers":{"turnraft":{
            "name":p.name,"base_url":p.endpoint,"wire_api":"responses",
            "experimental_bearer_token":self.0.secret
        }}});
        if !p.effort.is_empty() {
            params["config"]["model_reasoning_effort"] = json!(p.effort);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_are_read_only_and_exclude_invalid_profiles() {
        let temp = tempfile::tempdir().unwrap();
        let config = Config {
            app: "codex".into(),
            path: temp.path().join("config.toml"),
            storage: temp.path().join("codex.json"),
            layers: vec![],
        };
        let item = |endpoint: &str, secret: &str| json!({"profile":{"name":"Studio","id":"demo","protocol":"openai-responses","model":"gpt-5.4","endpoint":endpoint,"notes":"private-note"},"secret":secret});
        let content = json!({"profiles":[
            item("https://test.example/private","demo-secret"),
            item("http://test.example/private","demo-secret"),
            item("https://test.example/v1?token=secret","demo-secret"),
            item("https://test.example/v1","")
        ],"pending":{"before":"absent","after":"abc","next":null},"backup":null})
        .to_string();
        fs::write(&config.storage, &content).unwrap();
        let mut choices = candidates(&config).unwrap();
        assert_eq!(choices.len(), 1);
        let chosen = choices.pop().unwrap();
        assert_eq!(
            chosen.choice("token"),
            json!({"name":"Studio","model":"gpt-5.4","token":"token"})
        );
        let mut params = json!({"threadId":"sample"});
        chosen.attach(&mut params);
        assert_eq!(
            params["config"]["model_providers"]["turnraft"]["experimental_bearer_token"],
            "demo-secret"
        );
        assert!(!params.to_string().contains("private-note"));
        assert_eq!(fs::read_to_string(&config.storage).unwrap(), content);
        assert!(!config.path.exists());
    }
}
