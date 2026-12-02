use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use taut_protocol::{
    AgentRun, ApprovalDecisionRequest, AttachmentRecord, Channel, ChannelDeleteStrategy,
    CreateChannelRequest, Message, MessageBlock, MessageRevision, SearchHit, SendMessageRequest,
    SyncEnvelope, SyncEvent, UiProfile, UpdateUiProfileRequest, Workspace, new_id,
};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::db;
use crate::error::CoreError;
use crate::models::{SessionRecord, WorkspaceSnapshot};
use crate::seed;
use crate::sync;

const BROADCAST_CAPACITY: usize = 512;

pub(crate) struct CoreInner {
    db: Mutex<Connection>,
    data_dir: Option<PathBuf>,
    http: reqwest::Client,
    events_tx: broadcast::Sender<SyncEnvelope>,
    ws_tasks: Mutex<HashMap<String, JoinHandle<()>>>,
}

impl Drop for CoreInner {
    fn drop(&mut self) {
        if let Ok(mut tasks) = self.ws_tasks.lock() {
            for (_, handle) in tasks.drain() {
                handle.abort();
            }
        }
    }
}

/// Local-first SQLite + FTS5 core engine for Taut.
/// Thread-safe and cheaply cloneable via an internal `Arc`.
#[derive(Clone)]
pub struct TautCore {
    inner: Arc<CoreInner>,
}

impl TautCore {
    pub(crate) fn from_inner(inner: Arc<CoreInner>) -> Self {
        Self { inner }
    }

    /// Opens (or creates) a persistent Taut database inside `data_dir`.
    pub fn open(data_dir: PathBuf) -> Result<Self, CoreError> {
        std::fs::create_dir_all(&data_dir)?;
        std::fs::create_dir_all(data_dir.join("attachments"))?;
        let db_path = data_dir.join("taut.db");
        let conn = Connection::open(db_path)?;
        db::init_schema(&conn)?;
        Self::build(conn, Some(data_dir))
    }

    /// Opens an in-memory SQLite + FTS5 instance (useful for tests and ephemeral previews).
    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()?;
        db::init_schema(&conn)?;
        Self::build(conn, None)
    }

    fn build(conn: Connection, data_dir: Option<PathBuf>) -> Result<Self, CoreError> {
        let (events_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        Ok(Self {
            inner: Arc::new(CoreInner {
                db: Mutex::new(conn),
                data_dir,
                http,
                events_tx,
                ws_tasks: Mutex::new(HashMap::new()),
            }),
        })
    }

    pub fn data_dir(&self) -> Option<&Path> {
        self.inner.data_dir.as_deref()
    }

    fn lock_db(&self) -> Result<std::sync::MutexGuard<'_, Connection>, CoreError> {
        self.inner.db.lock().map_err(|_| CoreError::LockPoisoned)
    }

    fn emit(&self, workspace_id: &str, seq: i64, event: SyncEvent) {
        let envelope = SyncEnvelope {
            seq,
            workspace_id: workspace_id.to_string(),
            timestamp: Utc::now(),
            event,
        };
        let _ = self.inner.events_tx.send(envelope);
    }

    pub(crate) fn get_sync_cursor(&self, workspace_id: &str) -> Result<i64, CoreError> {
        let conn = self.lock_db()?;
        Ok(db::get_session(&conn, workspace_id)?
            .map(|s| s.sync_cursor)
            .unwrap_or(0))
    }

    fn remote_session(&self, workspace_id: &str) -> Result<Option<SessionRecord>, CoreError> {
        let conn = self.lock_db()?;
        Ok(db::get_session(&conn, workspace_id)?.filter(SessionRecord::is_remote))
    }

    // -----------------------------------------------------------------------
    // Demo seeding & Workspaces
    // -----------------------------------------------------------------------

    /// Idempotently seeds rich multi-workspace demo data for instant offline launch.
    pub fn seed_demo_workspace(&self) -> Result<WorkspaceSnapshot, CoreError> {
        let mut conn = self.lock_db()?;
        seed::seed_demo_workspace(&mut conn)
    }

    pub fn list_workspaces(&self) -> Result<Vec<Workspace>, CoreError> {
        let conn = self.lock_db()?;
        db::list_workspaces(&conn)
    }

    pub fn get_workspace_snapshot(&self, workspace_id: &str) -> Result<WorkspaceSnapshot, CoreError> {
        let conn = self.lock_db()?;
        db::get_workspace_snapshot(&conn, workspace_id)
    }

    pub fn update_workspace_policy(
        &self,
        workspace_id: &str,
        edit_history_visible: bool,
        compliance_mode: bool,
    ) -> Result<Workspace, CoreError> {
        let conn = self.lock_db()?;
        let mut ws = db::get_workspace(&conn, workspace_id)?;
        ws.edit_history_visible = edit_history_visible;
        ws.compliance_mode = compliance_mode;
        db::upsert_workspace(&conn, &ws)?;
        Ok(ws)
    }

    pub fn count_fts_rows_for_message(&self, message_id: &str) -> Result<i64, CoreError> {
        let conn = self.lock_db()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM messages_fts WHERE message_id = ?1",
            rusqlite::params![message_id],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    /// Authenticates against a remote `taut-server`, pulls initial sync state into SQLite + FTS5,
    /// and spawns a background WebSocket cursor catch-up sync task.
    pub async fn connect_workspace(
        &self,
        server_url: String,
        email: String,
        password: String,
        display_name: Option<String>,
        workspace_name: Option<String>,
        register: bool,
    ) -> Result<WorkspaceSnapshot, CoreError> {
        let auth = sync::authenticate(
            &self.inner.http,
            &server_url,
            email,
            password,
            display_name,
            workspace_name,
            register,
        )
        .await?;

        let pull = sync::pull_sync(&self.inner.http, &server_url, &auth.token, 0).await?;

        {
            let mut conn = self.lock_db()?;
            db::upsert_workspace(&conn, &auth.workspace)?;
            for ws in &pull.workspaces {
                db::upsert_workspace(&conn, ws)?;
            }

            db::upsert_session(
                &conn,
                &SessionRecord {
                    workspace_id: auth.workspace.id.clone(),
                    token: auth.token.clone(),
                    server_url: server_url.clone(),
                    principal_id: auth.principal.id.clone(),
                    sync_cursor: pull.latest_seq,
                    updated_at: Utc::now(),
                },
            )?;

            db::upsert_principal(&conn, &auth.principal)?;
            for p in &pull.principals {
                db::upsert_principal(&conn, p)?;
            }
            for cfg in &pull.agent_configs {
                db::upsert_agent_config(&conn, cfg)?;
            }
            // Insert parent channels before children (order by path depth).
            let mut channels_sorted = pull.channels.clone();
            channels_sorted.sort_by_key(|c| c.path.matches('.').count());
            for ch in &channels_sorted {
                db::upsert_channel(&conn, ch)?;
            }
            for msg in &pull.messages {
                db::upsert_message_with_dedup(&mut conn, msg, false)?;
            }
            if let Some(ref profile) = pull.ui_profile {
                db::upsert_ui_profile(&conn, profile)?;
            }
        }

        for env in pull.events {
            self.apply_sync_envelope(env)?;
        }

        // Spawn or replace background WS sync task for this workspace.
        let handle = sync::spawn_ws_sync_task(
            Arc::downgrade(&self.inner),
            auth.workspace.id.clone(),
            server_url,
            auth.token,
        );
        if let Ok(mut tasks) = self.inner.ws_tasks.lock() {
            if let Some(prev) = tasks.insert(auth.workspace.id.clone(), handle) {
                prev.abort();
            }
        }

        self.get_workspace_snapshot(&auth.workspace.id)
    }

    // -----------------------------------------------------------------------
    // Channels (Nested ltree hierarchy)
    // -----------------------------------------------------------------------

    pub fn list_channels(&self, workspace_id: &str) -> Result<Vec<Channel>, CoreError> {
        let conn = self.lock_db()?;
        db::list_channels(&conn, workspace_id)
    }

    pub async fn create_channel(&self, req: CreateChannelRequest) -> Result<Channel, CoreError> {
        if let Some(session) = self.remote_session(&req.workspace_id)? {
            match sync::remote_create_channel(&self.inner.http, &session, &req).await {
                Ok(remote_ch) => {
                    let seq = {
                        let conn = self.lock_db()?;
                        db::upsert_channel(&conn, &remote_ch)?;
                        db::next_workspace_seq(&conn, &req.workspace_id)?
                    };
                    self.emit(
                        &req.workspace_id,
                        seq,
                        SyncEvent::ChannelCreated {
                            channel: remote_ch.clone(),
                        },
                    );
                    return Ok(remote_ch);
                }
                Err(err) => {
                    warn!(workspace_id = %req.workspace_id, error = %err, "remote create_channel failed; falling back to local");
                }
            }
        }

        let (channel, seq) = {
            let conn = self.lock_db()?;
            let ch = db::create_channel_local(
                &conn,
                &req.workspace_id,
                req.parent_id.as_deref(),
                &req.name,
                req.slug.as_deref(),
                req.topic,
                req.is_private,
                req.inherit_parent_acl,
                req.is_dm,
            )?;
            let seq = db::next_workspace_seq(&conn, &req.workspace_id)?;
            (ch, seq)
        };

        self.emit(
            &req.workspace_id,
            seq,
            SyncEvent::ChannelCreated {
                channel: channel.clone(),
            },
        );
        Ok(channel)
    }

    pub async fn move_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        new_parent_id: Option<String>,
    ) -> Result<Channel, CoreError> {
        let (updated, descendants, seq) = {
            let mut conn = self.lock_db()?;
            let (ch, desc) =
                db::move_channel_local(&mut conn, workspace_id, channel_id, new_parent_id.as_deref())?;
            let seq = db::next_workspace_seq(&conn, workspace_id)?;
            (ch, desc, seq)
        };

        self.emit(
            workspace_id,
            seq,
            SyncEvent::ChannelUpdated {
                channel: updated.clone(),
            },
        );
        for d in descendants {
            self.emit(workspace_id, seq, SyncEvent::ChannelUpdated { channel: d });
        }

        if let Some(session) = self.remote_session(workspace_id)? {
            if let Err(err) =
                sync::remote_move_channel(&self.inner.http, &session, channel_id, new_parent_id)
                    .await
            {
                warn!(%workspace_id, %channel_id, error = %err, "remote move_channel failed");
            }
        }

        Ok(updated)
    }

    pub async fn delete_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        strategy: ChannelDeleteStrategy,
    ) -> Result<(), CoreError> {
        let (affected_ids, reparented_channels, seq) = {
            let mut conn = self.lock_db()?;
            let (affected, reparented) =
                db::delete_channel_local(&mut conn, workspace_id, channel_id, strategy)?;
            let seq = db::next_workspace_seq(&conn, workspace_id)?;
            (affected, reparented, seq)
        };

        for ch in reparented_channels {
            self.emit(workspace_id, seq, SyncEvent::ChannelUpdated { channel: ch });
        }
        self.emit(
            workspace_id,
            seq,
            SyncEvent::ChannelDeleted {
                channel_id: channel_id.to_string(),
                strategy,
                affected_channel_ids: affected_ids,
            },
        );

        if let Some(session) = self.remote_session(workspace_id)? {
            if let Err(err) =
                sync::remote_delete_channel(&self.inner.http, &session, channel_id, strategy).await
            {
                warn!(%workspace_id, %channel_id, error = %err, "remote delete_channel failed");
            }
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // Messages, Revisions, Reactions, FTS5 Search
    // -----------------------------------------------------------------------

    pub fn list_messages(
        &self,
        workspace_id: &str,
        channel_id: &str,
        thread_root_id: Option<&str>,
    ) -> Result<Vec<Message>, CoreError> {
        let conn = self.lock_db()?;
        db::list_messages(&conn, workspace_id, channel_id, thread_root_id)
    }

    pub fn list_message_revisions(
        &self,
        workspace_id: &str,
        message_id: &str,
    ) -> Result<Vec<MessageRevision>, CoreError> {
        let conn = self.lock_db()?;
        db::list_message_revisions(&conn, workspace_id, message_id)
    }

    pub async fn send_message(
        &self,
        workspace_id: &str,
        mut req: SendMessageRequest,
    ) -> Result<Message, CoreError> {
        if req.blocks.is_empty() {
            return Err(CoreError::Validation(
                "message must contain at least one block".into(),
            ));
        }

        // Deduplicate immediately if caller supplied a client_nonce that was already persisted.
        if let Some(ref nonce) = req.client_nonce {
            let conn = self.lock_db()?;
            if let Some(existing) = db::find_message_by_nonce(&conn, workspace_id, nonce)? {
                return Ok(existing);
            }
        }

        let client_nonce = req.client_nonce.clone().unwrap_or_else(new_id);
        req.client_nonce = Some(client_nonce.clone());

        let local_msg = {
            let mut conn = self.lock_db()?;
            let _ = db::get_channel(&conn, workspace_id, &req.channel_id)?;
            let author_id = db::resolve_current_principal_id(&conn, workspace_id)?;
            let seq = db::next_workspace_seq(&conn, workspace_id)?;
            let msg = Message {
                id: new_id(),
                workspace_id: workspace_id.to_string(),
                channel_id: req.channel_id.clone(),
                thread_root_id: req.thread_root_id.clone(),
                author_id,
                seq,
                client_nonce: Some(client_nonce),
                blocks: req.blocks.clone(),
                reactions: Vec::new(),
                reply_count: 0,
                latest_reply_at: None,
                edited_at: None,
                created_at: Utc::now(),
            };
            let (stored, _) = db::upsert_message_with_dedup(&mut conn, &msg, true)?;
            stored
        };

        self.emit(
            workspace_id,
            local_msg.seq,
            SyncEvent::MessageCreated {
                message: local_msg.clone(),
            },
        );

        // Forward to remote server if connected; reconcile authoritative ID/seq on success.
        if let Some(session) = self.remote_session(workspace_id)? {
            match sync::remote_send_message(&self.inner.http, &session, &req).await {
                Ok(remote_msg) => {
                    let reconciled = {
                        let mut conn = self.lock_db()?;
                        let (stored, _) =
                            db::upsert_message_with_dedup(&mut conn, &remote_msg, false)?;
                        db::advance_sync_cursor(&conn, workspace_id, stored.seq)?;
                        stored
                    };
                    if reconciled.id != local_msg.id || reconciled.seq != local_msg.seq {
                        self.emit(
                            workspace_id,
                            reconciled.seq,
                            SyncEvent::MessageUpdated {
                                message: reconciled.clone(),
                            },
                        );
                    }
                    return Ok(reconciled);
                }
                Err(err) => {
                    warn!(%workspace_id, error = %err, "remote send_message failed; keeping optimistic local message");
                }
            }
        }

        Ok(local_msg)
    }

    pub async fn edit_message(
        &self,
        workspace_id: &str,
        message_id: &str,
        blocks: Vec<MessageBlock>,
    ) -> Result<Message, CoreError> {
        if blocks.is_empty() {
            return Err(CoreError::Validation(
                "edited message must contain at least one block".into(),
            ));
        }

        let (updated, seq) = {
            let mut conn = self.lock_db()?;
            let msg = db::edit_message_local(&mut conn, workspace_id, message_id, blocks.clone())?;
            let seq = db::next_workspace_seq(&conn, workspace_id)?;
            (msg, seq)
        };

        self.emit(
            workspace_id,
            seq,
            SyncEvent::MessageUpdated {
                message: updated.clone(),
            },
        );

        if let Some(session) = self.remote_session(workspace_id)? {
            if let Err(err) =
                sync::remote_edit_message(&self.inner.http, &session, message_id, blocks).await
            {
                warn!(%workspace_id, %message_id, error = %err, "remote edit_message failed");
            }
        }

        Ok(updated)
    }

    pub async fn delete_message(
        &self,
        workspace_id: &str,
        message_id: &str,
    ) -> Result<(), CoreError> {
        let (outcome, seq) = {
            let mut conn = self.lock_db()?;
            let outcome = db::delete_message_local(&mut conn, workspace_id, message_id, None)?;
            let seq = db::next_workspace_seq(&conn, workspace_id)?;
            (outcome, seq)
        };

        self.emit(
            workspace_id,
            seq,
            SyncEvent::MessageDeleted {
                message_id: message_id.to_string(),
                channel_id: outcome.channel_id,
                thread_root_id: outcome.thread_root_id,
                purged: outcome.purged,
            },
        );

        if let Some(session) = self.remote_session(workspace_id)? {
            if let Err(err) =
                sync::remote_delete_message(&self.inner.http, &session, message_id).await
            {
                warn!(%workspace_id, %message_id, error = %err, "remote delete_message failed");
            }
        }

        Ok(())
    }

    pub async fn toggle_reaction(
        &self,
        workspace_id: &str,
        message_id: &str,
        emoji: &str,
    ) -> Result<Message, CoreError> {
        let (updated, seq) = {
            let mut conn = self.lock_db()?;
            let msg = db::toggle_reaction_local(&mut conn, workspace_id, message_id, emoji)?;
            let seq = db::next_workspace_seq(&conn, workspace_id)?;
            (msg, seq)
        };

        self.emit(
            workspace_id,
            seq,
            SyncEvent::ReactionUpdated {
                message_id: updated.id.clone(),
                channel_id: updated.channel_id.clone(),
                reactions: updated.reactions.clone(),
            },
        );

        if let Some(session) = self.remote_session(workspace_id)? {
            if let Err(err) =
                sync::remote_toggle_reaction(&self.inner.http, &session, message_id, emoji).await
            {
                warn!(%workspace_id, %message_id, error = %err, "remote toggle_reaction failed");
            }
        }

        Ok(updated)
    }

    pub fn search_messages(
        &self,
        workspace_id: &str,
        query: &str,
        channel_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<SearchHit>, CoreError> {
        let conn = self.lock_db()?;
        db::search_messages(&conn, workspace_id, query, channel_id, limit)
    }

    // -----------------------------------------------------------------------
    // Attachments
    // -----------------------------------------------------------------------

    pub async fn upload_attachment(
        &self,
        workspace_id: &str,
        channel_id: &str,
        filename: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<AttachmentRecord, CoreError> {
        let (uploaded_by, id) = {
            let conn = self.lock_db()?;
            let _ = db::get_channel(&conn, workspace_id, channel_id)?;
            let pid = db::resolve_current_principal_id(&conn, workspace_id)?;
            (pid, new_id())
        };

        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let sha256 = hex::encode(hasher.finalize());

        let safe_name: String = filename
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let safe_name = if safe_name.is_empty() {
            "attachment.bin".to_string()
        } else {
            safe_name
        };

        let storage_key = format!("{workspace_id}/{sha256}_{safe_name}");
        let local_path = match &self.inner.data_dir {
            Some(dir) => {
                let target_dir = dir.join("attachments").join(workspace_id);
                std::fs::create_dir_all(&target_dir)?;
                let path = target_dir.join(format!("{sha256}_{safe_name}"));
                std::fs::write(&path, bytes)?;
                Some(path)
            }
            None => None,
        };

        let local_path_str = local_path.as_ref().map(|p| p.to_string_lossy().to_string());
        let default_url = match &local_path_str {
            Some(p) => format!("file://{p}"),
            None => format!("taut-local://attachments/{storage_key}"),
        };

        let mut record = AttachmentRecord {
            id,
            workspace_id: workspace_id.to_string(),
            channel_id: channel_id.to_string(),
            uploaded_by,
            filename: filename.to_string(),
            mime_type: mime_type.to_string(),
            size_bytes: bytes.len() as u64,
            storage_key,
            sha256,
            url: default_url,
            created_at: Utc::now(),
        };

        if let Some(session) = self.remote_session(workspace_id)? {
            match sync::remote_upload_attachment(
                &self.inner.http,
                &session,
                channel_id,
                filename,
                mime_type,
                bytes.to_vec(),
            )
            .await
            {
                Ok(remote_rec) => {
                    record = remote_rec;
                }
                Err(err) => {
                    warn!(%workspace_id, %channel_id, error = %err, "remote upload_attachment failed; using local cache");
                }
            }
        }

        let conn = self.lock_db()?;
        db::insert_attachment(&conn, &record, local_path_str.as_deref())?;
        Ok(record)
    }

    pub fn list_attachments(
        &self,
        workspace_id: &str,
        channel_id: Option<&str>,
    ) -> Result<Vec<AttachmentRecord>, CoreError> {
        let conn = self.lock_db()?;
        db::list_attachments(&conn, workspace_id, channel_id)
    }

    // -----------------------------------------------------------------------
    // UI Profiles
    // -----------------------------------------------------------------------

    pub fn get_ui_profile(&self, workspace_id: &str) -> Result<UiProfile, CoreError> {
        let conn = self.lock_db()?;
        db::get_ui_profile(&conn, workspace_id)
    }

    pub async fn save_ui_profile(
        &self,
        workspace_id: &str,
        req: UpdateUiProfileRequest,
    ) -> Result<UiProfile, CoreError> {
        let (profile, seq) = {
            let conn = self.lock_db()?;
            let profile = db::save_ui_profile_local(&conn, workspace_id, req.clone())?;
            let seq = db::next_workspace_seq(&conn, workspace_id)?;
            (profile, seq)
        };

        self.emit(
            workspace_id,
            seq,
            SyncEvent::UiProfileUpdated {
                profile: profile.clone(),
            },
        );

        if let Some(session) = self.remote_session(workspace_id)? {
            if let Err(err) =
                sync::remote_save_ui_profile(&self.inner.http, &session, &req).await
            {
                warn!(%workspace_id, error = %err, "remote save_ui_profile failed");
            }
        }

        Ok(profile)
    }

    // -----------------------------------------------------------------------
    // Agents, Approvals & Sync Envelopes
    // -----------------------------------------------------------------------

    pub async fn decide_approval(
        &self,
        workspace_id: &str,
        req: ApprovalDecisionRequest,
    ) -> Result<Option<Message>, CoreError> {
        let (updated_opt, seq) = {
            let mut conn = self.lock_db()?;
            let updated = db::decide_approval_local(
                &mut conn,
                workspace_id,
                &req.run_id,
                &req.approval_id,
                req.approved,
            )?;
            let seq = db::next_workspace_seq(&conn, workspace_id)?;
            (updated, seq)
        };

        if let Some(ref updated) = updated_opt {
            self.emit(
                workspace_id,
                seq,
                SyncEvent::MessageUpdated {
                    message: updated.clone(),
                },
            );
        }

        if let Some(session) = self.remote_session(workspace_id)? {
            if let Err(err) = sync::remote_decide_approval(&self.inner.http, &session, &req).await {
                warn!(%workspace_id, run_id = %req.run_id, error = %err, "remote decide_approval failed");
            }
        }

        Ok(updated_opt)
    }

    pub fn record_agent_run(&self, run: AgentRun) -> Result<(), CoreError> {
        let seq = {
            let conn = self.lock_db()?;
            db::upsert_agent_run(&conn, &run)?;
            db::next_workspace_seq(&conn, &run.workspace_id)?
        };
        self.emit(
            &run.workspace_id.clone(),
            seq,
            SyncEvent::AgentRunUpdated { run },
        );
        Ok(())
    }

    pub fn list_agent_runs(&self, workspace_id: &str) -> Result<Vec<AgentRun>, CoreError> {
        let conn = self.lock_db()?;
        db::list_agent_runs(&conn, workspace_id)
    }

    pub fn insert_remote_message(&self, msg: Message) -> Result<Message, CoreError> {
        let (stored, inserted) = {
            let mut conn = self.lock_db()?;
            let res = db::upsert_message_with_dedup(&mut conn, &msg, true)?;
            db::advance_sync_cursor(&conn, &msg.workspace_id, res.0.seq)?;
            res
        };

        let event = if inserted {
            SyncEvent::MessageCreated {
                message: stored.clone(),
            }
        } else {
            SyncEvent::MessageUpdated {
                message: stored.clone(),
            }
        };
        self.emit(&stored.workspace_id, stored.seq, event);
        Ok(stored)
    }

    pub fn apply_sync_envelope(&self, env: SyncEnvelope) -> Result<(), CoreError> {
        {
            let mut conn = self.lock_db()?;
            match &env.event {
                SyncEvent::ChannelCreated { channel } | SyncEvent::ChannelUpdated { channel } => {
                    db::upsert_channel(&conn, channel)?;
                }
                SyncEvent::ChannelDeleted {
                    channel_id,
                    strategy,
                    ..
                } => {
                    // Ignore NotFound if already deleted locally.
                    match db::delete_channel_local(&mut conn, &env.workspace_id, channel_id, *strategy)
                    {
                        Ok(_) | Err(CoreError::NotFound(_)) => {}
                        Err(err) => return Err(err),
                    }
                }
                SyncEvent::MessageCreated { message } => {
                    db::upsert_message_with_dedup(&mut conn, message, true)?;
                }
                SyncEvent::MessageUpdated { message } => {
                    db::upsert_message_with_dedup(&mut conn, message, false)?;
                }
                SyncEvent::MessageDeleted {
                    message_id,
                    purged,
                    ..
                } => {
                    match db::delete_message_local(
                        &mut conn,
                        &env.workspace_id,
                        message_id,
                        Some(*purged),
                    ) {
                        Ok(_) | Err(CoreError::NotFound(_)) => {}
                        Err(err) => return Err(err),
                    }
                }
                SyncEvent::ReactionUpdated {
                    message_id,
                    reactions,
                    ..
                } => {
                    db::replace_reactions_local(&mut conn, &env.workspace_id, message_id, reactions)?;
                }
                SyncEvent::PrincipalUpdated { principal } => {
                    db::upsert_principal(&conn, principal)?;
                }
                SyncEvent::AgentRunUpdated { run } => {
                    db::upsert_agent_run(&conn, run)?;
                }
                SyncEvent::AgentRunEventAdded { .. } => {}
                SyncEvent::UiProfileUpdated { profile } => {
                    db::upsert_ui_profile(&conn, profile)?;
                }
            }
            db::advance_sync_cursor(&conn, &env.workspace_id, env.seq)?;
        }

        let _ = self.inner.events_tx.send(env);
        Ok(())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SyncEnvelope> {
        self.inner.events_tx.subscribe()
    }
}
