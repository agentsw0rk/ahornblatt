//! File adapter for the port `ChatHistoryStore` (F07.2, ADR-0037).

use std::path::PathBuf;

use ahornblatt_agents::memory::ChatHistoryStore;
use ahornblatt_graph::NodeError;
use ahornblatt_prompt::Message;
use futures_util::future::BoxFuture;

use crate::checkpoints::safe_file_name;

/// Stores the history of each conversation as `<directory>/<conversation-id>.json`, conversations
/// of a user under `<directory>/users/<hex>/` (ADR-0060).
#[derive(Debug, Clone)]
pub struct FileChatHistoryStore {
    dir: PathBuf,
    private: bool,
}

impl FileChatHistoryStore {
    /// Store in the directory `dir`; it is created on the first save.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            private: false,
        }
    }

    /// Like [`FileChatHistoryStore::new`], but for histories only their owner may read (the
    /// studio assistant's, which hold the user's wishes and the open spec).
    ///
    /// Files are written with mode 0600 in folders with mode 0700 (Unix; elsewhere unchanged). The
    /// temporary file of the atomic write is created with that mode, so the content is never
    /// readable by others, and files and folders below `dir` that exist with wider modes are
    /// tightened when the store is opened.
    pub fn private(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        #[cfg(unix)]
        tighten(&dir);
        Self { dir, private: true }
    }

    /// Creates the folder of `file` (and its parents); a private store makes them 0700.
    async fn create_dirs(&self, folder: &std::path::Path) -> std::io::Result<()> {
        #[cfg(unix)]
        if self.private {
            let mut builder = tokio::fs::DirBuilder::new();
            builder.recursive(true).mode(0o700);
            builder.create(folder).await?;
            // Folders that existed with a wider mode: the store's own folders only.
            for own in folder
                .ancestors()
                .take_while(|path| path.starts_with(&self.dir))
            {
                restrict(own, 0o700);
            }
            return Ok(());
        }
        tokio::fs::create_dir_all(folder).await
    }

    /// Writes `bytes` to the temporary file `partial`; a private store creates it with mode 0600.
    async fn write_partial(&self, partial: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
        #[cfg(unix)]
        if self.private {
            use tokio::io::AsyncWriteExt;
            // A leftover with a wider mode would keep it: create the file anew.
            let _ = tokio::fs::remove_file(partial).await;
            let mut options = tokio::fs::OpenOptions::new();
            options.write(true).create_new(true).mode(0o600);
            let mut handle = options.open(partial).await?;
            handle.write_all(bytes).await?;
            return handle.flush().await;
        }
        tokio::fs::write(partial, bytes).await
    }

    /// File for the key `key`: `<dir>/<id>.json`, for conversations of a user
    /// (`users/<hex>/<id>`, see `conversation_key`) `<dir>/users/<hex>/<id>.json` (ADR-0060).
    fn path(&self, key: &str) -> Result<PathBuf, NodeError> {
        let Some(scoped) = key.strip_prefix("users/") else {
            return Ok(self.dir.join(safe_file_name(key, "conversation ID")?));
        };
        let user_dir = scoped.split_once('/').and_then(|(hex, id)| {
            let hex_valid = !hex.is_empty()
                && hex.len() % 2 == 0
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
            hex_valid.then_some((hex, id))
        });
        let (hex, id) = user_dir.ok_or_else(|| format!("invalid conversation key '{key}'"))?;
        Ok(self
            .dir
            .join("users")
            .join(hex)
            .join(safe_file_name(id, "conversation ID")?))
    }
}

impl ChatHistoryStore for FileChatHistoryStore {
    fn load<'a>(
        &'a self,
        conversation_id: &'a str,
    ) -> BoxFuture<'a, Result<Vec<Message>, NodeError>> {
        Box::pin(async move {
            let file = self.path(conversation_id)?;
            match tokio::fs::read(&file).await {
                Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
                Err(error) => Err(error.into()),
            }
        })
    }

    fn save<'a>(
        &'a self,
        conversation_id: &'a str,
        messages: &'a [Message],
    ) -> BoxFuture<'a, Result<(), NodeError>> {
        Box::pin(async move {
            let file = self.path(conversation_id)?;
            if let Some(dir) = file.parent() {
                self.create_dirs(dir).await?;
            }
            let partial = file.with_extension("json.partial");
            self.write_partial(&partial, &serde_json::to_vec_pretty(messages)?)
                .await?;
            tokio::fs::rename(&partial, &file).await?;
            Ok(())
        })
    }
}

/// Sets `mode` on `path` when others or the group have access (not on links).
#[cfg(unix)]
fn restrict(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && !meta.file_type().is_symlink()
        && meta.permissions().mode() & 0o077 != 0
    {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
}

/// Tightens `dir` and everything below it: folders to 0700, files to 0600.
#[cfg(unix)]
fn tighten(dir: &std::path::Path) {
    restrict(dir, 0o700);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => tighten(&entry.path()),
            Ok(kind) if kind.is_file() => restrict(&entry.path(), 0o600),
            _ => {}
        }
    }
}

/// Conversation store in the database at `url` (`sqlite://file.db`, `postgres://…`;
/// ADR-0048).
#[cfg(feature = "sql")]
pub async fn sql_chat_history_store(
    url: &str,
) -> Result<std::sync::Arc<dyn ChatHistoryStore>, String> {
    ahornblatt_store_sql::SqlChatHistoryStore::connect(url)
        .await
        .map(|store| std::sync::Arc::new(store) as std::sync::Arc<dyn ChatHistoryStore>)
        .map_err(|error| format!("{url}: {error}"))
}
