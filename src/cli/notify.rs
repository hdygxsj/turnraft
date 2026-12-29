use anyhow::{ensure, Result};
use std::io::{self, IsTerminal, Read};
use turnraft::desk::{post_notice, NoticeLevel};

#[derive(clap::Args)]
pub struct NotifyArgs {
    /// Label supplied by the caller (1–48 characters)
    #[arg(long)]
    app: String,
    /// Single line of up to 160 characters. Omit to pipe UTF-8 text on stdin.
    #[arg(long)]
    title: Option<String>,
    #[arg(long, value_enum, default_value = "info")]
    level: NoticeLevel,
}

impl NotifyArgs {
    pub fn run(self, json: bool) -> Result<()> {
        let title = match self.title {
            Some(title) => title,
            None => {
                let stdin = io::stdin();
                ensure!(
                    !stdin.is_terminal(),
                    "Provide --title or pipe a single line on stdin"
                );
                // Up to 160 four-byte code points, CRLF and one byte for overflow.
                let mut text = String::new();
                stdin.lock().take(643).read_to_string(&mut text)?;
                if text.ends_with('\n') {
                    text.pop();
                    if text.ends_with('\r') {
                        text.pop();
                    }
                }
                text
            }
        };
        let receipt = post_notice(&self.app, &title, self.level)?;
        if json {
            println!("{}", serde_json::to_string(&receipt)?);
        } else if receipt.masked {
            println!("Queued {} with possible credentials masked", receipt.id);
        } else {
            println!("Queued {}", receipt.id);
        }
        Ok(())
    }
}
