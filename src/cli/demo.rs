use anyhow::Result;
use turnraft::{Detail, Role};

#[derive(clap::Args)]
pub struct DemoArgs {
    /// Start with this agent and copy to the other format
    #[arg(long, default_value = "codex", value_parser = ["codex", "claude"])]
    from: String,
    /// Preview the example without creating a destination session
    #[arg(long)]
    dry_run: bool,
    #[arg(long, default_value = "en", value_parser = ["en", "zh"])]
    language: String,
}

impl DemoArgs {
    pub fn run(&self, json: bool) -> Result<()> {
        let chinese = self.language == "zh";
        let demo = turnraft::demo(&self.from, chinese, self.dry_run)?;
        if json {
            println!("{}", serde_json::to_string_pretty(&demo)?);
            return Ok(());
        }
        let (sender, receiver) = if demo.from == "codex" {
            ("Codex", "Claude Code")
        } else {
            ("Claude Code", "Codex")
        };
        let intro = if chinese {
            "离线示例"
        } else {
            "Offline demo"
        };
        let agent = if self.dry_run { sender } else { receiver };
        println!("{intro}  {sender} → {receiver}");
        for m in &demo.messages {
            let label = match (&m.detail, m.role) {
                (Some(Detail::Call { name, .. }), _) => name,
                (Some(_), _) if chinese => "结果",
                (Some(_), _) => "Result",
                (None, Role::User) if chinese => "你",
                (None, Role::User) => "You",
                (None, Role::Assistant) => agent,
            };
            println!("{label}  {}", m.text);
        }
        let status = match (demo.verification.is_some(), chinese) {
            (false, true) => "仅预览，未创建副本",
            (false, false) => "Preview only. No copy created.",
            (true, true) => "副本校验通过，原会话未变，临时文件已清理",
            (true, false) => "Verified copy. Source unchanged. Temporary files removed.",
        };
        let (texts, pairs) = (demo.text_count, demo.native_pairs);
        if chinese {
            println!("{texts} 条消息 · {pairs} 对工具调用与结果 · {status}");
        } else {
            println!("{texts} messages · {pairs} tool pair · {status}");
        }
        Ok(())
    }
}
