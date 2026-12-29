//! A real copy in an isolated library. The caller can select only the source
//! format and language. No home, project path or transcript comes from the UI.
use super::*;
use serde_json::json;

#[derive(Serialize)]
pub struct Demo {
    pub from: &'static str,
    pub to: &'static str,
    pub messages: Vec<Message>,
    pub text_count: usize,
    pub native_pairs: usize,
    pub source_tools: Vec<Value>,
    pub copied_tools: Vec<Value>,
    pub verification: Option<CopyCheck>,
}

pub fn demo(from: &str, chinese: bool, dry_run: bool) -> Result<Demo> {
    let route = match from {
        "codex" => ("codex", "claude"),
        "claude" => ("claude", "codex"),
        _ => bail!("Choose codex or claude for the demo"),
    };
    let scratch = tempfile::Builder::new()
        .prefix("turnraft-demo-")
        .tempdir()?;
    let result = run(&scratch.path().canonicalize()?, route, chinese, dry_run);
    scratch
        .close()
        .context("Could not remove temporary demo files")?;
    result
}

fn run(
    root: &Path,
    (from, to): (&'static str, &'static str),
    chinese: bool,
    dry_run: bool,
) -> Result<Demo> {
    let mut library = Library::new(root.join("claude"), root.join("codex"));
    library.journal = copies::Journal::local(root.join("receipts"));
    let project = root.join("bookstore");
    for folder in [
        library.session_home(from)?,
        library.session_home(to)?,
        &project,
    ] {
        fs::create_dir(folder)?;
    }
    let text = |role, zh: &str, en: &str| {
        Message::plain(role, if chinese { zh } else { en }.to_owned(), None)
    };
    let call_id = json!("call_bookstore");
    let chat = Chat {
        project,
        messages: vec![
            text(
                Role::User,
                "书店满多少免运费？",
                "When does the bookstore offer free shipping?",
            ),
            Message::call(
                &json!("Read"),
                &call_id,
                &json!({"file_path":"shipping.json"}),
                None,
            )
            .context("Invalid demo call")?,
            Message::result(
                &call_id,
                &json!(r#"{"free_shipping_min":80,"currency":"CNY"}"#),
                false,
                None,
                &mut Skipped::default(),
            )
            .context("Invalid demo result")?,
            text(
                Role::Assistant,
                "订单满 80 元免运费。",
                "Shipping is free on orders of ¥80 or more.",
            ),
            text(
                Role::User,
                "那 65 元的订单还差多少？",
                "How much more do I need on a ¥65 order?",
            ),
            text(
                Role::Assistant,
                "再买 15 元就够了。",
                "Another ¥15 gets you free shipping.",
            ),
        ],
        ..Default::default()
    };
    let source = adapter(from)?;
    let id = Uuid::new_v4();
    let now = Utc::now();
    let home = library.session_home(from)?;
    let folder = source
        .project_folder(home, &chat.project)
        .context("Missing demo folder")?;
    let path = home
        .join(source.root())
        .join(source.relative_path(&folder, id, now));
    fs::create_dir_all(path.parent().context("Invalid demo path")?)?;
    let mut original = Vec::new();
    source.encode(&mut original, Some("openai"), id, &chat, now)?;
    fs::write(&path, &original)?;
    let key = format!("{from}:{id}");
    let plan = library.preview(&key)?;
    verify(&chat, &plan.chat)?;
    let review = library.review_copy(&plan, to)?;
    ensure!(
        review.preservation.native_pairs == 1 && !review.has_record(),
        "Unexpected demo preview"
    );
    let mut report = Demo {
        from,
        to,
        text_count: review.count,
        native_pairs: review.preservation.native_pairs,
        messages: plan.chat.messages,
        source_tools: native_tools(&original)?,
        copied_tools: Vec::new(),
        verification: None,
    };
    if !dry_run {
        let receipt = library.copy_reviewed(&key, to, &review.token)?;
        let dest = format!("{to}:{}", receipt.id);
        let copy = library.preview(&dest)?;
        verify(&chat, &copy.chat)?;
        let check = library
            .check_copies(&[dest])?
            .pop()
            .context("Missing demo verification")?;
        ensure!(
            check.status == CopyStatus::Match,
            "Could not verify the demo copy"
        );
        report.messages = copy.chat.messages;
        report.copied_tools = native_tools(&fs::read(receipt.path)?)?;
        report.verification = Some(check);
    }
    ensure!(fs::read(path)? == original, "Demo source changed");
    for message in &mut report.messages {
        message.ts = None;
    }
    Ok(report)
}

// Show the actual native tool blocks, without any session metadata or paths.
fn native_tools(bytes: &[u8]) -> Result<Vec<Value>> {
    let mut tools = Vec::new();
    for row in serde_json::Deserializer::from_slice(bytes).into_iter::<Value>() {
        let row = row?;
        let block = if row["type"] == "response_item" {
            &row["payload"]
        } else {
            &row["message"]["content"][0]
        };
        if matches!(
            block["type"].as_str(),
            Some("function_call" | "function_call_output" | "tool_use" | "tool_result")
        ) {
            tools.push(block.clone());
        }
    }
    ensure!(tools.len() == 2, "Missing demo tool blocks");
    Ok(tools)
}
