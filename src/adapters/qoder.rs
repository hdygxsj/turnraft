use super::claude::Claude;
use super::*;

pub(super) struct QoderCli;
impl Adapter for QoderCli {
    fn format(&self) -> Format {
        Format {
            tools: Tools::Blocks,
            images: false,
        }
    }
    fn name(&self) -> &'static str {
        "qoder-cli"
    }
    fn resume(&self, id: Uuid) -> String {
        format!("qodercli --resume {id}")
    }
    fn root(&self) -> &'static str {
        "projects"
    }
    fn matches(&self, relative: &Path) -> bool {
        relative.components().count() == 2
            || (relative.components().count() == 3
                && relative
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|x| x == "transcript"))
    }
    fn reader(&self) -> Box<dyn Reader> {
        Claude.reader()
    }
    fn relative_path(&self, cwd: &Path, id: Uuid, now: DateTime<Utc>) -> PathBuf {
        Claude.relative_path(&cwd.canonicalize().unwrap_or_else(|_| cwd.into()), id, now)
    }
    fn encode(
        &self,
        out: &mut dyn Write,
        _: Option<&str>,
        id: Uuid,
        chat: &Chat,
        now: DateTime<Utc>,
    ) -> Result<()> {
        super::claude::encode_chain(out, id, chat, now, true)
    }
}
