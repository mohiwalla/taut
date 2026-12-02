use std::collections::{BTreeMap, HashMap};
use std::sync::RwLock;

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use taut_protocol::*;

use crate::auth::hash_password;
use crate::error::{ServerError, ServerResult};
use crate::store::{HumanAccountRecord, SessionContext, Store};

#[derive(Debug, Clone)]
struct SessionRecord {
    token: String,
    principal_id: PrincipalId,
    workspace_id: WorkspaceId,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
struct MagicLinkRecord {
    email: String,
    expires_at: DateTime<Utc>,
    consumed: bool,
}

#[derive(Debug, Clone)]
struct StoredMessage {
    message: Message,
    deleted: bool,
}

#[derive(Default)]
struct Inner {
    workspaces: HashMap<WorkspaceId, Workspace>,
    workspace_order: Vec<WorkspaceId>,
    principals: HashMap<PrincipalId, Principal>,
    human_accounts: HashMap<String, HumanAccountRecord>,
    sessions: HashMap<String, SessionRecord>,
    magic_links: HashMap<String, MagicLinkRecord>,
    agent_configs: HashMap<PrincipalId, AgentConfig>,
    channels: HashMap<ChannelId, Channel>,
    channel_members: Vec<ChannelMember>,
    messages: HashMap<MessageId, StoredMessage>,
    message_revisions: HashMap<MessageId, Vec<MessageRevision>>,
    attachments: HashMap<AttachmentId, AttachmentRecord>,
    agent_runs: HashMap<AgentRunId, AgentRun>,
    agent_run_events: HashMap<AgentRunId, Vec<AgentRunEvent>>,
    ui_profiles: HashMap<(PrincipalId, WorkspaceId), UiProfile>,
    sync_events: HashMap<WorkspaceId, Vec<SyncEnvelope>>,
    next_seq: i64,
}

impl Inner {
    fn push_event(&mut self, workspace_id: &str, event: SyncEvent) -> SyncEnvelope {
        self.next_seq += 1;
        let env = SyncEnvelope {
            seq: self.next_seq,
            workspace_id: workspace_id.to_string(),
            timestamp: Utc::now(),
            event,
        };
        self.sync_events
            .entry(workspace_id.to_string())
            .or_default()
            .push(env.clone());
        env
    }

    fn next_message_seq(&mut self) -> i64 {
        self.next_seq += 1;
        self.next_seq
    }

    fn unique_handle(&self, workspace_id: &str, raw: &str) -> String {
        let base = sanitize_ltree_label(raw);
        let mut candidate = base.clone();
        let mut idx = 2u32;
        while self
            .principals
            .values()
            .any(|p| p.workspace_id == workspace_id && p.handle == candidate)
        {
            candidate = format!("{base}_{idx}");
            idx += 1;
        }
        candidate
    }

    fn unique_workspace_slug(&self, raw: &str) -> String {
        let base = sanitize_ltree_label(raw).replace('_', "-");
        let mut candidate = base.clone();
        let mut idx = 2u32;
        while self.workspaces.values().any(|w| w.slug == candidate) {
            candidate = format!("{base}-{idx}");
            idx += 1;
        }
        candidate
    }

    fn ensure_workspace(
        &mut self,
        workspace_name: Option<&str>,
        server_url: &str,
    ) -> (Workspace, Vec<SyncEnvelope>) {
        if let Some(name) = workspace_name.filter(|s| !s.trim().is_empty()) {
            return self.create_workspace_with_general(name.trim(), server_url);
        }
        if let Some(first_id) = self.workspace_order.first()
            && let Some(ws) = self.workspaces.get(first_id).cloned()
        {
            return (ws, Vec::new());
        }
        self.create_workspace_with_general("Taut Workspace", server_url)
    }

    fn create_workspace_with_general(
        &mut self,
        name: &str,
        server_url: &str,
    ) -> (Workspace, Vec<SyncEnvelope>) {
        let now = Utc::now();
        let ws_id = new_id();
        let slug = self.unique_workspace_slug(name);
        let ws = Workspace {
            id: ws_id.clone(),
            name: name.to_string(),
            slug,
            server_url: server_url.to_string(),
            edit_history_visible: true,
            compliance_mode: false,
            created_at: now,
        };
        self.workspaces.insert(ws_id.clone(), ws.clone());
        self.workspace_order.push(ws_id.clone());

        let general = Channel {
            id: new_id(),
            workspace_id: ws_id.clone(),
            parent_id: None,
            path: "general".to_string(),
            slug: "general".to_string(),
            name: "general".to_string(),
            topic: Some("Workspace-wide announcements and discussion".to_string()),
            is_private: false,
            inherit_parent_acl: true,
            is_dm: false,
            unread_count: 0,
            mention_count: 0,
            archived_at: None,
            created_at: now,
        };
        self.channels.insert(general.id.clone(), general.clone());
        let env = self.push_event(&ws_id, SyncEvent::ChannelCreated { channel: general });
        (ws, vec![env])
    }

    fn issue_session(
        &mut self,
        principal_id: &str,
        workspace_id: &str,
        session_token: &str,
    ) -> ServerResult<AuthResponse> {
        let principal = self
            .principals
            .get(principal_id)
            .cloned()
            .ok_or_else(|| ServerError::NotFound("principal not found".to_string()))?;
        let workspace = self
            .workspaces
            .get(workspace_id)
            .cloned()
            .ok_or_else(|| ServerError::NotFound("workspace not found".to_string()))?;
        let session = SessionRecord {
            token: session_token.to_string(),
            principal_id: principal.id.clone(),
            workspace_id: workspace.id.clone(),
            expires_at: Utc::now() + Duration::days(30),
        };
        self.sessions.insert(session.token.clone(), session);
        Ok(AuthResponse {
            token: session_token.to_string(),
            principal,
            workspace,
        })
    }
}

pub struct MemoryStore {
    inner: RwLock<Inner>,
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryStore {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(Inner::default()),
        }
    }

    /// Seeds a rich demo workspace (`demo@taut.local` / `taut-demo-123`) for `--dev-memory --seed-demo`.
    pub fn with_demo_seed(server_url: &str) -> Self {
        let store = Self::new();
        let now = Utc::now();
        let mut inner = store.inner.write().expect("memory store lock");

        let ws_id = "ws_demo".to_string();
        let ws = Workspace {
            id: ws_id.clone(),
            name: "Taut Engineering".to_string(),
            slug: "taut-eng".to_string(),
            server_url: server_url.to_string(),
            edit_history_visible: true,
            compliance_mode: false,
            created_at: now,
        };
        inner.workspaces.insert(ws_id.clone(), ws);
        inner.workspace_order.push(ws_id.clone());

        let human = Principal {
            id: "u_demo".to_string(),
            workspace_id: ws_id.clone(),
            kind: PrincipalKind::Human,
            handle: "demo".to_string(),
            display_name: "Demo Engineer".to_string(),
            avatar_url: None,
            status: PresenceStatus::Online,
            status_text: Some("Building Taut".to_string()),
            metadata: serde_json::json!({}),
            created_at: now,
        };
        let codex = Principal {
            id: "a_codex".to_string(),
            workspace_id: ws_id.clone(),
            kind: PrincipalKind::Agent,
            handle: "codex".to_string(),
            display_name: "Codex".to_string(),
            avatar_url: None,
            status: PresenceStatus::Online,
            status_text: Some("Local paired · ACP".to_string()),
            metadata: serde_json::json!({ "harness": "codex" }),
            created_at: now,
        };
        inner.principals.insert(human.id.clone(), human.clone());
        inner.principals.insert(codex.id.clone(), codex.clone());

        if let Ok(pw_hash) = hash_password("taut-demo-123") {
            inner.human_accounts.insert(
                "demo@taut.local".to_string(),
                HumanAccountRecord {
                    id: new_id(),
                    principal_id: human.id.clone(),
                    workspace_id: ws_id.clone(),
                    email: "demo@taut.local".to_string(),
                    password_hash: Some(pw_hash),
                    oidc_provider: None,
                    oidc_subject: None,
                },
            );
        }

        inner.agent_configs.insert(
            codex.id.clone(),
            AgentConfig {
                principal_id: codex.id.clone(),
                workspace_id: ws_id.clone(),
                owner_principal_id: human.id.clone(),
                execution_mode: AgentExecutionMode::LocalPaired,
                harness: AgentHarnessKind::Codex,
                model: Some("gpt-5.3-codex".to_string()),
                capabilities: vec!["code_diff".into(), "mcp".into()],
                endpoint_url: None,
                command: Some("codex".to_string()),
            },
        );

        let channels = vec![
            Channel {
                id: "ch_general".to_string(),
                workspace_id: ws_id.clone(),
                parent_id: None,
                path: "general".to_string(),
                slug: "general".to_string(),
                name: "general".to_string(),
                topic: Some("Announcements & releases".to_string()),
                is_private: false,
                inherit_parent_acl: true,
                is_dm: false,
                unread_count: 0,
                mention_count: 0,
                archived_at: None,
                created_at: now,
            },
            Channel {
                id: "ch_eng".to_string(),
                workspace_id: ws_id.clone(),
                parent_id: None,
                path: "engineering".to_string(),
                slug: "engineering".to_string(),
                name: "engineering".to_string(),
                topic: Some("Rust core, Axum server, and Tauri desktop".to_string()),
                is_private: false,
                inherit_parent_acl: true,
                is_dm: false,
                unread_count: 0,
                mention_count: 0,
                archived_at: None,
                created_at: now,
            },
            Channel {
                id: "ch_backend".to_string(),
                workspace_id: ws_id.clone(),
                parent_id: Some("ch_eng".to_string()),
                path: "engineering.backend".to_string(),
                slug: "backend".to_string(),
                name: "backend".to_string(),
                topic: Some("Postgres ltree & cursor sync".to_string()),
                is_private: false,
                inherit_parent_acl: true,
                is_dm: false,
                unread_count: 0,
                mention_count: 0,
                archived_at: None,
                created_at: now,
            },
            Channel {
                id: "ch_sync".to_string(),
                workspace_id: ws_id.clone(),
                parent_id: Some("ch_backend".to_string()),
                path: "engineering.backend.sync".to_string(),
                slug: "sync".to_string(),
                name: "sync".to_string(),
                topic: Some("SQLite FTS5 & live WS fanout".to_string()),
                is_private: false,
                inherit_parent_acl: true,
                is_dm: false,
                unread_count: 0,
                mention_count: 0,
                archived_at: None,
                created_at: now,
            },
        ];

        for ch in channels {
            inner.channels.insert(ch.id.clone(), ch);
        }

        let seq = inner.next_message_seq();
        let welcome = Message {
            id: "msg_welcome".to_string(),
            workspace_id: ws_id.clone(),
            channel_id: "ch_general".to_string(),
            thread_root_id: None,
            author_id: human.id.clone(),
            seq,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Welcome to **Taut** (`--dev-memory --seed-demo`). Sign in with `demo@taut.local` / `taut-demo-123` or register a new account.".to_string(),
            }],
            reactions: vec![],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        };
        inner.messages.insert(
            welcome.id.clone(),
            StoredMessage {
                message: welcome,
                deleted: false,
            },
        );

        inner.ui_profiles.insert(
            (human.id.clone(), ws_id.clone()),
            UiProfile::default_for(human.id, ws_id),
        );

        drop(inner);
        store
    }

    /// Configures workspace toggles (`edit_history_visible`, `compliance_mode`), useful for tests.
    pub fn set_workspace_policies(
        &self,
        workspace_id: &str,
        edit_history_visible: bool,
        compliance_mode: bool,
    ) -> ServerResult<Workspace> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        let ws = inner
            .workspaces
            .get_mut(workspace_id)
            .ok_or_else(|| ServerError::NotFound("workspace not found".to_string()))?;
        ws.edit_history_visible = edit_history_visible;
        ws.compliance_mode = compliance_mode;
        Ok(ws.clone())
    }
}

#[async_trait]
impl Store for MemoryStore {
    async fn register_human(
        &self,
        email: &str,
        password_hash: &str,
        display_name: &str,
        handle: Option<&str>,
        workspace_name: Option<&str>,
        server_url: &str,
        session_token: &str,
    ) -> ServerResult<(AuthResponse, Vec<SyncEnvelope>)> {
        let normalized_email = email.trim().to_ascii_lowercase();
        if normalized_email.is_empty() || !normalized_email.contains('@') {
            return Err(ServerError::BadRequest("invalid email address".to_string()));
        }

        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        if inner.human_accounts.contains_key(&normalized_email) {
            return Err(ServerError::Conflict(
                "an account with this email already exists".to_string(),
            ));
        }

        let (workspace, mut events) = inner.ensure_workspace(workspace_name, server_url);
        let raw_handle = handle
            .filter(|h| !h.trim().is_empty())
            .unwrap_or_else(|| {
                if !display_name.trim().is_empty() {
                    display_name
                } else {
                    normalized_email.split('@').next().unwrap_or("member")
                }
            });
        let unique_handle = inner.unique_handle(&workspace.id, raw_handle);
        let now = Utc::now();
        let principal = Principal {
            id: new_id(),
            workspace_id: workspace.id.clone(),
            kind: PrincipalKind::Human,
            handle: unique_handle,
            display_name: if display_name.trim().is_empty() {
                normalized_email
                    .split('@')
                    .next()
                    .unwrap_or("Member")
                    .to_string()
            } else {
                display_name.trim().to_string()
            },
            avatar_url: None,
            status: PresenceStatus::Online,
            status_text: None,
            metadata: serde_json::json!({}),
            created_at: now,
        };
        inner
            .principals
            .insert(principal.id.clone(), principal.clone());
        inner.human_accounts.insert(
            normalized_email.clone(),
            HumanAccountRecord {
                id: new_id(),
                principal_id: principal.id.clone(),
                workspace_id: workspace.id.clone(),
                email: normalized_email,
                password_hash: Some(password_hash.to_string()),
                oidc_provider: None,
                oidc_subject: None,
            },
        );
        inner.ui_profiles.insert(
            (principal.id.clone(), workspace.id.clone()),
            UiProfile::default_for(principal.id.clone(), workspace.id.clone()),
        );
        events.push(inner.push_event(
            &workspace.id,
            SyncEvent::PrincipalUpdated {
                principal: principal.clone(),
            },
        ));
        let auth = inner.issue_session(&principal.id, &workspace.id, session_token)?;
        Ok((auth, events))
    }

    async fn find_human_by_email(&self, email: &str) -> ServerResult<Option<HumanAccountRecord>> {
        let normalized = email.trim().to_ascii_lowercase();
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        Ok(inner.human_accounts.get(&normalized).cloned())
    }

    async fn create_session(
        &self,
        principal_id: &str,
        workspace_id: &str,
        session_token: &str,
    ) -> ServerResult<AuthResponse> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        inner.issue_session(principal_id, workspace_id, session_token)
    }

    async fn get_session(&self, session_token: &str) -> ServerResult<Option<SessionContext>> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        let Some(sess) = inner.sessions.get(session_token) else {
            return Ok(None);
        };
        if sess.expires_at <= Utc::now() {
            return Ok(None);
        }
        let Some(principal) = inner.principals.get(&sess.principal_id).cloned() else {
            return Ok(None);
        };
        let Some(workspace) = inner.workspaces.get(&sess.workspace_id).cloned() else {
            return Ok(None);
        };
        Ok(Some(SessionContext {
            token: sess.token.clone(),
            principal,
            workspace,
        }))
    }

    async fn create_magic_link(
        &self,
        email: &str,
        token: &str,
        expires_at: DateTime<Utc>,
    ) -> ServerResult<()> {
        let normalized = email.trim().to_ascii_lowercase();
        if normalized.is_empty() || !normalized.contains('@') {
            return Err(ServerError::BadRequest("invalid email address".to_string()));
        }
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        inner.magic_links.insert(
            token.to_string(),
            MagicLinkRecord {
                email: normalized,
                expires_at,
                consumed: false,
            },
        );
        Ok(())
    }

    async fn consume_magic_link(&self, token: &str) -> ServerResult<Option<String>> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        let Some(rec) = inner.magic_links.get_mut(token) else {
            return Ok(None);
        };
        if rec.consumed || rec.expires_at <= Utc::now() {
            return Ok(None);
        }
        rec.consumed = true;
        Ok(Some(rec.email.clone()))
    }

    async fn ensure_human_by_email(
        &self,
        email: &str,
        server_url: &str,
        session_token: &str,
    ) -> ServerResult<(AuthResponse, Vec<SyncEnvelope>)> {
        let normalized = email.trim().to_ascii_lowercase();
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        if let Some(acc) = inner.human_accounts.get(&normalized).cloned() {
            let auth = inner.issue_session(&acc.principal_id, &acc.workspace_id, session_token)?;
            return Ok((auth, Vec::new()));
        }

        let (workspace, mut events) = inner.ensure_workspace(None, server_url);
        let default_name = normalized.split('@').next().unwrap_or("member").to_string();
        let handle = inner.unique_handle(&workspace.id, &default_name);
        let principal = Principal {
            id: new_id(),
            workspace_id: workspace.id.clone(),
            kind: PrincipalKind::Human,
            handle,
            display_name: default_name,
            avatar_url: None,
            status: PresenceStatus::Online,
            status_text: None,
            metadata: serde_json::json!({}),
            created_at: Utc::now(),
        };
        inner
            .principals
            .insert(principal.id.clone(), principal.clone());
        inner.human_accounts.insert(
            normalized.clone(),
            HumanAccountRecord {
                id: new_id(),
                principal_id: principal.id.clone(),
                workspace_id: workspace.id.clone(),
                email: normalized,
                password_hash: None,
                oidc_provider: None,
                oidc_subject: None,
            },
        );
        inner.ui_profiles.insert(
            (principal.id.clone(), workspace.id.clone()),
            UiProfile::default_for(principal.id.clone(), workspace.id.clone()),
        );
        events.push(inner.push_event(
            &workspace.id,
            SyncEvent::PrincipalUpdated {
                principal: principal.clone(),
            },
        ));
        let auth = inner.issue_session(&principal.id, &workspace.id, session_token)?;
        Ok((auth, events))
    }

    async fn upsert_oidc_account(
        &self,
        provider: &str,
        subject: &str,
        email: &str,
        display_name: &str,
        avatar_url: Option<&str>,
        server_url: &str,
        session_token: &str,
    ) -> ServerResult<(AuthResponse, Vec<SyncEnvelope>)> {
        let normalized_email = email.trim().to_ascii_lowercase();
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        // 1. Lookup by (oidc_provider, oidc_subject)
        if let Some(acc) = inner
            .human_accounts
            .values()
            .find(|a| {
                a.oidc_provider.as_deref() == Some(provider)
                    && a.oidc_subject.as_deref() == Some(subject)
            })
            .cloned()
        {
            if let Some(p) = inner.principals.get_mut(&acc.principal_id) {
                if !display_name.trim().is_empty() {
                    p.display_name = display_name.trim().to_string();
                }
                if avatar_url.is_some() {
                    p.avatar_url = avatar_url.map(ToString::to_string);
                }
            }
            let auth = inner.issue_session(&acc.principal_id, &acc.workspace_id, session_token)?;
            return Ok((auth, Vec::new()));
        }

        // 2. Link to existing account with same email
        if let Some(acc) = inner.human_accounts.get_mut(&normalized_email) {
            acc.oidc_provider = Some(provider.to_string());
            acc.oidc_subject = Some(subject.to_string());
            let pid = acc.principal_id.clone();
            let wid = acc.workspace_id.clone();
            if let Some(p) = inner.principals.get_mut(&pid)
                && avatar_url.is_some()
            {
                p.avatar_url = avatar_url.map(ToString::to_string);
            }
            let auth = inner.issue_session(&pid, &wid, session_token)?;
            return Ok((auth, Vec::new()));
        }

        // 3. Provision new account & principal
        let (workspace, mut events) = inner.ensure_workspace(None, server_url);
        let handle = inner.unique_handle(&workspace.id, display_name);
        let principal = Principal {
            id: new_id(),
            workspace_id: workspace.id.clone(),
            kind: PrincipalKind::Human,
            handle,
            display_name: display_name.trim().to_string(),
            avatar_url: avatar_url.map(ToString::to_string),
            status: PresenceStatus::Online,
            status_text: None,
            metadata: serde_json::json!({ "oidc_provider": provider }),
            created_at: Utc::now(),
        };
        inner
            .principals
            .insert(principal.id.clone(), principal.clone());
        inner.human_accounts.insert(
            normalized_email.clone(),
            HumanAccountRecord {
                id: new_id(),
                principal_id: principal.id.clone(),
                workspace_id: workspace.id.clone(),
                email: normalized_email,
                password_hash: None,
                oidc_provider: Some(provider.to_string()),
                oidc_subject: Some(subject.to_string()),
            },
        );
        inner.ui_profiles.insert(
            (principal.id.clone(), workspace.id.clone()),
            UiProfile::default_for(principal.id.clone(), workspace.id.clone()),
        );
        events.push(inner.push_event(
            &workspace.id,
            SyncEvent::PrincipalUpdated {
                principal: principal.clone(),
            },
        ));
        let auth = inner.issue_session(&principal.id, &workspace.id, session_token)?;
        Ok((auth, events))
    }

    async fn get_workspace(&self, workspace_id: &str) -> ServerResult<Option<Workspace>> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        Ok(inner.workspaces.get(workspace_id).cloned())
    }

    async fn list_channels(&self, workspace_id: &str) -> ServerResult<Vec<Channel>> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        let mut out: Vec<Channel> = inner
            .channels
            .values()
            .filter(|c| c.workspace_id == workspace_id)
            .cloned()
            .collect();
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    async fn get_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
    ) -> ServerResult<Option<Channel>> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        Ok(inner
            .channels
            .get(channel_id)
            .filter(|c| c.workspace_id == workspace_id)
            .cloned())
    }

    async fn create_channel(
        &self,
        workspace_id: &str,
        creator_id: &str,
        req: CreateChannelRequest,
    ) -> ServerResult<(Channel, Vec<SyncEnvelope>)> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        let parent_path = if let Some(ref pid) = req.parent_id {
            let parent = inner
                .channels
                .get(pid)
                .filter(|c| c.workspace_id == workspace_id)
                .ok_or_else(|| ServerError::NotFound(format!("parent channel '{pid}' not found")))?;
            Some(parent.path.clone())
        } else {
            None
        };

        let slug_source = req.slug.as_deref().unwrap_or(&req.name);
        let slug = sanitize_ltree_label(slug_source);
        let path = build_channel_path(parent_path.as_deref(), &slug);

        if inner
            .channels
            .values()
            .any(|c| c.workspace_id == workspace_id && c.path == path)
        {
            return Err(ServerError::Conflict(format!(
                "channel path '{path}' already exists"
            )));
        }

        let channel = Channel {
            id: new_id(),
            workspace_id: workspace_id.to_string(),
            parent_id: req.parent_id,
            path,
            slug,
            name: req.name.trim().to_string(),
            topic: req.topic,
            is_private: req.is_private,
            inherit_parent_acl: req.inherit_parent_acl,
            is_dm: req.is_dm,
            unread_count: 0,
            mention_count: 0,
            archived_at: None,
            created_at: Utc::now(),
        };

        inner.channels.insert(channel.id.clone(), channel.clone());
        inner.channel_members.push(ChannelMember {
            channel_id: channel.id.clone(),
            principal_id: creator_id.to_string(),
            role: ChannelRole::Owner,
        });

        let env = inner.push_event(
            workspace_id,
            SyncEvent::ChannelCreated {
                channel: channel.clone(),
            },
        );
        Ok((channel, vec![env]))
    }

    async fn move_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        new_parent_id: Option<&str>,
    ) -> ServerResult<(Channel, Vec<SyncEnvelope>)> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        let target = inner
            .channels
            .get(channel_id)
            .filter(|c| c.workspace_id == workspace_id)
            .cloned()
            .ok_or_else(|| ServerError::NotFound(format!("channel '{channel_id}' not found")))?;

        let new_parent = if let Some(pid) = new_parent_id {
            let p = inner
                .channels
                .get(pid)
                .filter(|c| c.workspace_id == workspace_id)
                .cloned()
                .ok_or_else(|| {
                    ServerError::NotFound(format!("new parent channel '{pid}' not found"))
                })?;
            let target_prefix = format!("{}.", target.path);
            if p.id == target.id || p.path == target.path || p.path.starts_with(&target_prefix) {
                return Err(ServerError::BadRequest(
                    "cannot move a channel under itself or one of its descendants".to_string(),
                ));
            }
            Some(p)
        } else {
            None
        };

        let old_path = target.path.clone();
        let old_prefix = format!("{old_path}.");
        let new_path = build_channel_path(
            new_parent.as_ref().map(|p| p.path.as_str()),
            &target.slug,
        );

        // Check path collisions for target and descendants
        let descendant_ids: Vec<ChannelId> = inner
            .channels
            .values()
            .filter(|c| {
                c.workspace_id == workspace_id
                    && c.id != target.id
                    && c.path.starts_with(&old_prefix)
            })
            .map(|c| c.id.clone())
            .collect();

        let moving_set: Vec<&str> = std::iter::once(target.id.as_str())
            .chain(descendant_ids.iter().map(String::as_str))
            .collect();

        if inner.channels.values().any(|c| {
            c.workspace_id == workspace_id
                && !moving_set.contains(&c.id.as_str())
                && c.path == new_path
        }) {
            return Err(ServerError::Conflict(format!(
                "destination channel path '{new_path}' already exists"
            )));
        }

        let updated_target = {
            let ch = inner.channels.get_mut(channel_id).expect("checked");
            ch.parent_id = new_parent.as_ref().map(|p| p.id.clone());
            ch.path = new_path.clone();
            ch.clone()
        };

        let mut updated_descendants = Vec::new();
        for desc_id in descendant_ids {
            if let Some(ch) = inner.channels.get_mut(&desc_id) {
                let suffix = ch.path.strip_prefix(&old_prefix).unwrap_or("");
                ch.path = format!("{new_path}.{suffix}");
                updated_descendants.push(ch.clone());
            }
        }
        updated_descendants.sort_by(|a, b| a.path.cmp(&b.path));

        let mut events = vec![inner.push_event(
            workspace_id,
            SyncEvent::ChannelUpdated {
                channel: updated_target.clone(),
            },
        )];
        for ch in updated_descendants {
            events.push(inner.push_event(workspace_id, SyncEvent::ChannelUpdated { channel: ch }));
        }

        Ok((updated_target, events))
    }

    async fn delete_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        strategy: ChannelDeleteStrategy,
    ) -> ServerResult<(Vec<ChannelId>, Vec<SyncEnvelope>)> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        let target = inner
            .channels
            .get(channel_id)
            .filter(|c| c.workspace_id == workspace_id)
            .cloned()
            .ok_or_else(|| ServerError::NotFound(format!("channel '{channel_id}' not found")))?;

        let target_prefix = format!("{}.", target.path);
        let mut affected = vec![target.id.clone()];
        let mut events = Vec::new();

        match strategy {
            ChannelDeleteStrategy::Cascade => {
                let to_delete: Vec<ChannelId> = inner
                    .channels
                    .values()
                    .filter(|c| {
                        c.workspace_id == workspace_id
                            && (c.id == target.id || c.path.starts_with(&target_prefix))
                    })
                    .map(|c| c.id.clone())
                    .collect();

                for cid in &to_delete {
                    inner.channels.remove(cid);
                    if cid != &target.id {
                        affected.push(cid.clone());
                    }
                }
                inner
                    .channel_members
                    .retain(|m| !to_delete.contains(&m.channel_id));
                let deleted_msg_ids: Vec<MessageId> = inner
                    .messages
                    .values()
                    .filter(|m| to_delete.contains(&m.message.channel_id))
                    .map(|m| m.message.id.clone())
                    .collect();
                for mid in deleted_msg_ids {
                    inner.messages.remove(&mid);
                    inner.message_revisions.remove(&mid);
                }
            }
            ChannelDeleteStrategy::ReparentToParent => {
                let grandparent_path = target
                    .parent_id
                    .as_ref()
                    .and_then(|pid| inner.channels.get(pid))
                    .map(|p| p.path.clone());

                let descendant_ids: Vec<ChannelId> = inner
                    .channels
                    .values()
                    .filter(|c| {
                        c.workspace_id == workspace_id
                            && c.id != target.id
                            && c.path.starts_with(&target_prefix)
                    })
                    .map(|c| c.id.clone())
                    .collect();

                // Verify no path collisions before mutating
                for desc_id in &descendant_ids {
                    let ch = &inner.channels[desc_id];
                    let suffix = ch.path.strip_prefix(&target_prefix).unwrap_or(&ch.slug);
                    let next_path = match &grandparent_path {
                        Some(gp) => format!("{gp}.{suffix}"),
                        None => suffix.to_string(),
                    };
                    if inner.channels.values().any(|other| {
                        other.workspace_id == workspace_id
                            && other.id != target.id
                            && !descendant_ids.contains(&other.id)
                            && other.path == next_path
                    }) {
                        return Err(ServerError::Conflict(format!(
                            "reparenting would collide with existing channel path '{next_path}'"
                        )));
                    }
                }

                let mut reparented = Vec::new();
                for desc_id in descendant_ids {
                    if let Some(ch) = inner.channels.get_mut(&desc_id) {
                        if ch.parent_id.as_deref() == Some(target.id.as_str()) {
                            ch.parent_id = target.parent_id.clone();
                        }
                        let suffix = ch.path.strip_prefix(&target_prefix).unwrap_or(&ch.slug);
                        ch.path = match &grandparent_path {
                            Some(gp) => format!("{gp}.{suffix}"),
                            None => suffix.to_string(),
                        };
                        affected.push(ch.id.clone());
                        reparented.push(ch.clone());
                    }
                }
                reparented.sort_by(|a, b| a.path.cmp(&b.path));

                inner.channels.remove(&target.id);
                inner.channel_members.retain(|m| m.channel_id != target.id);
                let deleted_msg_ids: Vec<MessageId> = inner
                    .messages
                    .values()
                    .filter(|m| m.message.channel_id == target.id)
                    .map(|m| m.message.id.clone())
                    .collect();
                for mid in deleted_msg_ids {
                    inner.messages.remove(&mid);
                    inner.message_revisions.remove(&mid);
                }

                for ch in reparented {
                    events.push(inner.push_event(
                        workspace_id,
                        SyncEvent::ChannelUpdated { channel: ch },
                    ));
                }
            }
        }

        events.push(inner.push_event(
            workspace_id,
            SyncEvent::ChannelDeleted {
                channel_id: target.id,
                strategy,
                affected_channel_ids: affected.clone(),
            },
        ));
        Ok((affected, events))
    }

    async fn list_messages(
        &self,
        workspace_id: &str,
        channel_id: &str,
        query: ListMessagesQuery,
    ) -> ServerResult<Vec<Message>> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        if !inner
            .channels
            .get(channel_id)
            .is_some_and(|c| c.workspace_id == workspace_id)
        {
            return Err(ServerError::NotFound(format!(
                "channel '{channel_id}' not found"
            )));
        }

        let mut list: Vec<Message> = inner
            .messages
            .values()
            .filter(|sm| {
                !sm.deleted
                    && sm.message.workspace_id == workspace_id
                    && sm.message.channel_id == channel_id
                    && match &query.thread_root_id {
                        Some(root_id) => sm.message.thread_root_id.as_deref() == Some(root_id.as_str()),
                        None => sm.message.thread_root_id.is_none(),
                    }
                    && query.before_seq.is_none_or(|b| sm.message.seq < b)
            })
            .map(|sm| sm.message.clone())
            .collect();

        list.sort_by_key(|m| m.seq);
        let limit = query.limit.unwrap_or(100).clamp(1, 500) as usize;
        if list.len() > limit {
            let start = list.len() - limit;
            list = list.split_off(start);
        }
        Ok(list)
    }

    async fn get_message(
        &self,
        workspace_id: &str,
        message_id: &str,
    ) -> ServerResult<Option<Message>> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        Ok(inner
            .messages
            .get(message_id)
            .filter(|sm| !sm.deleted && sm.message.workspace_id == workspace_id)
            .map(|sm| sm.message.clone()))
    }

    async fn send_message(
        &self,
        workspace_id: &str,
        author_id: &str,
        req: SendMessageRequest,
    ) -> ServerResult<(Message, Vec<SyncEnvelope>)> {
        if req.blocks.is_empty() {
            return Err(ServerError::BadRequest(
                "message blocks cannot be empty".to_string(),
            ));
        }
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        if !inner
            .channels
            .get(&req.channel_id)
            .is_some_and(|c| c.workspace_id == workspace_id)
        {
            return Err(ServerError::NotFound(format!(
                "channel '{}' not found",
                req.channel_id
            )));
        }

        if let Some(ref root_id) = req.thread_root_id {
            let valid_root = inner.messages.get(root_id).is_some_and(|sm| {
                !sm.deleted
                    && sm.message.workspace_id == workspace_id
                    && sm.message.channel_id == req.channel_id
            });
            if !valid_root {
                return Err(ServerError::NotFound(format!(
                    "thread root message '{root_id}' not found in channel"
                )));
            }
        }

        let now = Utc::now();
        let seq = inner.next_message_seq();
        let message = Message {
            id: new_id(),
            workspace_id: workspace_id.to_string(),
            channel_id: req.channel_id,
            thread_root_id: req.thread_root_id.clone(),
            author_id: author_id.to_string(),
            seq,
            client_nonce: req.client_nonce,
            blocks: req.blocks,
            reactions: Vec::new(),
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        };

        inner.messages.insert(
            message.id.clone(),
            StoredMessage {
                message: message.clone(),
                deleted: false,
            },
        );

        let mut events = Vec::new();
        if let Some(ref root_id) = req.thread_root_id
            && let Some(root) = inner.messages.get_mut(root_id)
        {
            root.message.reply_count += 1;
            root.message.latest_reply_at = Some(now);
            let updated_root = root.message.clone();
            events.push(inner.push_event(
                workspace_id,
                SyncEvent::MessageUpdated {
                    message: updated_root,
                },
            ));
        }

        events.push(inner.push_event(
            workspace_id,
            SyncEvent::MessageCreated {
                message: message.clone(),
            },
        ));
        Ok((message, events))
    }

    async fn edit_message(
        &self,
        workspace_id: &str,
        editor_id: &str,
        message_id: &str,
        blocks: Vec<MessageBlock>,
    ) -> ServerResult<(Message, Vec<SyncEnvelope>)> {
        if blocks.is_empty() {
            return Err(ServerError::BadRequest(
                "message blocks cannot be empty".to_string(),
            ));
        }
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        let edit_history_visible = inner
            .workspaces
            .get(workspace_id)
            .map(|w| w.edit_history_visible)
            .unwrap_or(true);

        let (prev_blocks, updated_message) = {
            let sm = inner
                .messages
                .get_mut(message_id)
                .filter(|sm| !sm.deleted && sm.message.workspace_id == workspace_id)
                .ok_or_else(|| ServerError::NotFound(format!("message '{message_id}' not found")))?;
            let prev = sm.message.blocks.clone();
            sm.message.blocks = blocks;
            sm.message.edited_at = Some(Utc::now());
            (prev, sm.message.clone())
        };

        if edit_history_visible {
            inner
                .message_revisions
                .entry(message_id.to_string())
                .or_default()
                .push(MessageRevision {
                    id: new_id(),
                    message_id: message_id.to_string(),
                    blocks: prev_blocks,
                    edited_by: editor_id.to_string(),
                    edited_at: updated_message.edited_at.unwrap_or_else(Utc::now),
                });
        }

        let env = inner.push_event(
            workspace_id,
            SyncEvent::MessageUpdated {
                message: updated_message.clone(),
            },
        );
        Ok((updated_message, vec![env]))
    }

    async fn list_message_revisions(
        &self,
        workspace_id: &str,
        message_id: &str,
    ) -> ServerResult<Vec<MessageRevision>> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        let visible = inner
            .workspaces
            .get(workspace_id)
            .map(|w| w.edit_history_visible)
            .unwrap_or(true);
        if !visible {
            return Ok(Vec::new());
        }
        Ok(inner
            .message_revisions
            .get(message_id)
            .cloned()
            .unwrap_or_default())
    }

    async fn delete_message(
        &self,
        workspace_id: &str,
        _actor_id: &str,
        message_id: &str,
    ) -> ServerResult<(bool, Vec<SyncEnvelope>)> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        let compliance_mode = inner
            .workspaces
            .get(workspace_id)
            .map(|w| w.compliance_mode)
            .unwrap_or(false);

        let target = inner
            .messages
            .get(message_id)
            .filter(|sm| !sm.deleted && sm.message.workspace_id == workspace_id)
            .map(|sm| sm.message.clone())
            .ok_or_else(|| ServerError::NotFound(format!("message '{message_id}' not found")))?;

        let purged = !compliance_mode;
        if purged {
            inner.messages.remove(message_id);
            inner.message_revisions.remove(message_id);
        } else if let Some(sm) = inner.messages.get_mut(message_id) {
            sm.deleted = true;
        }

        let mut events = Vec::new();
        if let Some(ref root_id) = target.thread_root_id
            && let Some(root) = inner.messages.get_mut(root_id)
        {
            if root.message.reply_count > 0 {
                root.message.reply_count -= 1;
            }
            let updated_root = root.message.clone();
            events.push(inner.push_event(
                workspace_id,
                SyncEvent::MessageUpdated {
                    message: updated_root,
                },
            ));
        }

        events.push(inner.push_event(
            workspace_id,
            SyncEvent::MessageDeleted {
                message_id: target.id,
                channel_id: target.channel_id,
                thread_root_id: target.thread_root_id,
                purged,
            },
        ));
        Ok((purged, events))
    }

    async fn toggle_reaction(
        &self,
        workspace_id: &str,
        principal_id: &str,
        message_id: &str,
        emoji: &str,
    ) -> ServerResult<(Message, Vec<SyncEnvelope>)> {
        let trimmed = emoji.trim();
        if trimmed.is_empty() {
            return Err(ServerError::BadRequest("emoji cannot be empty".to_string()));
        }
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        let updated = {
            let sm = inner
                .messages
                .get_mut(message_id)
                .filter(|sm| !sm.deleted && sm.message.workspace_id == workspace_id)
                .ok_or_else(|| ServerError::NotFound(format!("message '{message_id}' not found")))?;

            if let Some(existing) = sm.message.reactions.iter_mut().find(|r| r.emoji == trimmed) {
                if existing.principal_ids.iter().any(|p| p == principal_id) {
                    existing.principal_ids.retain(|p| p != principal_id);
                } else {
                    existing.principal_ids.push(principal_id.to_string());
                }
                existing.count = existing.principal_ids.len() as u32;
                sm.message.reactions.retain(|r| r.count > 0);
            } else {
                sm.message.reactions.push(ReactionSummary {
                    emoji: trimmed.to_string(),
                    count: 1,
                    principal_ids: vec![principal_id.to_string()],
                });
            }
            sm.message.clone()
        };

        let env = inner.push_event(
            workspace_id,
            SyncEvent::ReactionUpdated {
                message_id: updated.id.clone(),
                channel_id: updated.channel_id.clone(),
                reactions: updated.reactions.clone(),
            },
        );
        Ok((updated, vec![env]))
    }

    async fn search_messages(
        &self,
        workspace_id: &str,
        query: SearchQuery,
    ) -> ServerResult<Vec<SearchHit>> {
        let q = query.q.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let tokens: Vec<&str> = q.split_whitespace().collect();
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        let mut hits = Vec::new();
        for sm in inner.messages.values() {
            if sm.deleted || sm.message.workspace_id != workspace_id {
                continue;
            }
            if let Some(ref cid) = query.channel_id
                && &sm.message.channel_id != cid
            {
                continue;
            }
            let text = extract_blocks_plain_text(&sm.message.blocks);
            let lower = text.to_ascii_lowercase();
            let exact_pos = lower.find(&q);
            let all_tokens_match = tokens.iter().all(|tok| lower.contains(tok));
            if exact_pos.is_none() && !all_tokens_match {
                continue;
            }
            let match_pos = exact_pos.unwrap_or_else(|| {
                tokens
                    .first()
                    .and_then(|t| lower.find(t))
                    .unwrap_or(0)
            });

            let snippet = build_snippet(&text, match_pos, q.len());
            let rank = if exact_pos.is_some() {
                2.0 / (match_pos as f64 + 1.0)
            } else {
                1.0 / (match_pos as f64 + 1.0)
            };
            let (channel_name, channel_path) = inner
                .channels
                .get(&sm.message.channel_id)
                .map(|c| (c.name.clone(), c.path.clone()))
                .unwrap_or_else(|| ("unknown".to_string(), "unknown".to_string()));
            hits.push(SearchHit {
                message: sm.message.clone(),
                channel_name,
                channel_path,
                snippet,
                rank,
            });
        }

        hits.sort_by(|a, b| {
            b.rank
                .partial_cmp(&a.rank)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.message.seq.cmp(&a.message.seq))
        });
        let limit = query.limit.unwrap_or(50).clamp(1, 200) as usize;
        hits.truncate(limit);
        Ok(hits)
    }

    async fn create_attachment(&self, record: AttachmentRecord) -> ServerResult<AttachmentRecord> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        if !inner
            .channels
            .get(&record.channel_id)
            .is_some_and(|c| c.workspace_id == record.workspace_id)
        {
            return Err(ServerError::NotFound(format!(
                "channel '{}' not found",
                record.channel_id
            )));
        }
        inner.attachments.insert(record.id.clone(), record.clone());
        Ok(record)
    }

    async fn get_attachment_by_id(
        &self,
        attachment_id: &str,
    ) -> ServerResult<Option<AttachmentRecord>> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        Ok(inner.attachments.get(attachment_id).cloned())
    }

    async fn register_agent(
        &self,
        workspace_id: &str,
        owner_id: &str,
        req: RegisterAgentRequest,
    ) -> ServerResult<((Principal, AgentConfig), Vec<SyncEnvelope>)> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        let handle = inner.unique_handle(workspace_id, &req.handle);
        let principal = Principal {
            id: new_id(),
            workspace_id: workspace_id.to_string(),
            kind: PrincipalKind::Agent,
            handle,
            display_name: req.display_name,
            avatar_url: None,
            status: PresenceStatus::Online,
            status_text: req.model.clone(),
            metadata: serde_json::json!({
                "harness": req.harness,
                "execution_mode": req.execution_mode,
            }),
            created_at: Utc::now(),
        };
        let config = AgentConfig {
            principal_id: principal.id.clone(),
            workspace_id: workspace_id.to_string(),
            owner_principal_id: owner_id.to_string(),
            execution_mode: req.execution_mode,
            harness: req.harness,
            model: req.model,
            capabilities: req.capabilities,
            endpoint_url: req.endpoint_url,
            command: req.command,
        };
        inner
            .principals
            .insert(principal.id.clone(), principal.clone());
        inner
            .agent_configs
            .insert(principal.id.clone(), config.clone());

        let env = inner.push_event(
            workspace_id,
            SyncEvent::PrincipalUpdated {
                principal: principal.clone(),
            },
        );
        Ok(((principal, config), vec![env]))
    }

    async fn start_agent_run(
        &self,
        workspace_id: &str,
        triggered_by: &str,
        req: StartAgentRunRequest,
    ) -> ServerResult<(AgentRun, Vec<SyncEnvelope>)> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        if !inner
            .channels
            .get(&req.channel_id)
            .is_some_and(|c| c.workspace_id == workspace_id)
        {
            return Err(ServerError::NotFound(format!(
                "channel '{}' not found",
                req.channel_id
            )));
        }

        let cfg = inner
            .agent_configs
            .get(&req.agent_id)
            .filter(|c| c.workspace_id == workspace_id)
            .cloned()
            .ok_or_else(|| {
                ServerError::NotFound(format!("agent '{}' not found", req.agent_id))
            })?;

        let now = Utc::now();
        let run = AgentRun {
            id: new_id(),
            workspace_id: workspace_id.to_string(),
            agent_id: req.agent_id,
            channel_id: req.channel_id,
            thread_root_id: req.thread_root_id,
            triggered_by: triggered_by.to_string(),
            execution_mode: cfg.execution_mode,
            harness: cfg.harness,
            status: AgentRunStatus::Running,
            harness_session_ref: None,
            prompt: req.prompt,
            created_at: now,
            updated_at: now,
        };
        inner.agent_runs.insert(run.id.clone(), run.clone());

        let started_evt = AgentRunEvent {
            id: new_id(),
            run_id: run.id.clone(),
            seq: 1,
            kind: AgentRunEventKind::Started,
            payload: serde_json::json!({ "prompt": run.prompt }),
            created_at: now,
        };
        inner
            .agent_run_events
            .entry(run.id.clone())
            .or_default()
            .push(started_evt.clone());

        let events = vec![
            inner.push_event(
                workspace_id,
                SyncEvent::AgentRunUpdated { run: run.clone() },
            ),
            inner.push_event(
                workspace_id,
                SyncEvent::AgentRunEventAdded { event: started_evt },
            ),
        ];
        Ok((run, events))
    }

    async fn decide_approval(
        &self,
        workspace_id: &str,
        decided_by: &str,
        req: ApprovalDecisionRequest,
    ) -> ServerResult<(Option<Message>, Vec<SyncEnvelope>)> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        let now = Utc::now();
        let next_status = if req.approved {
            ApprovalStatus::Approved
        } else {
            ApprovalStatus::Denied
        };

        let mut updated_message: Option<Message> = None;
        for sm in inner.messages.values_mut() {
            if sm.deleted || sm.message.workspace_id != workspace_id {
                continue;
            }
            let mut matched = false;
            for block in &mut sm.message.blocks {
                if let MessageBlock::ApprovalCard {
                    run_id,
                    approval_id,
                    status,
                    decided_by: card_decider,
                    decided_at: card_decided_at,
                    ..
                } = block
                    && approval_id == &req.approval_id
                    && (req.run_id.is_empty() || run_id == &req.run_id)
                {
                    *status = next_status;
                    *card_decider = Some(decided_by.to_string());
                    *card_decided_at = Some(now);
                    matched = true;
                }
            }
            if matched {
                sm.message.edited_at = Some(now);
                updated_message = Some(sm.message.clone());
                break;
            }
        }

        let mut events = Vec::new();

        if let Some(run) = inner.agent_runs.get_mut(&req.run_id)
            && run.workspace_id == workspace_id
        {
            run.status = if req.approved {
                AgentRunStatus::Running
            } else {
                AgentRunStatus::Cancelled
            };
            run.updated_at = now;
            let updated_run = run.clone();
            let run_events = inner.agent_run_events.entry(req.run_id.clone()).or_default();
            let next_evt_seq = (run_events.len() as i64) + 1;
            let run_evt = AgentRunEvent {
                id: new_id(),
                run_id: req.run_id.clone(),
                seq: next_evt_seq,
                kind: AgentRunEventKind::ApprovalDecided,
                payload: serde_json::json!({
                    "approval_id": req.approval_id,
                    "approved": req.approved,
                    "decided_by": decided_by,
                    "comment": req.comment,
                }),
                created_at: now,
            };
            run_events.push(run_evt.clone());
            events.push(inner.push_event(
                workspace_id,
                SyncEvent::AgentRunUpdated { run: updated_run },
            ));
            events.push(inner.push_event(
                workspace_id,
                SyncEvent::AgentRunEventAdded { event: run_evt },
            ));
        }

        if let Some(ref msg) = updated_message {
            events.push(inner.push_event(
                workspace_id,
                SyncEvent::MessageUpdated {
                    message: msg.clone(),
                },
            ));
        }

        Ok((updated_message, events))
    }

    async fn get_ui_profile(
        &self,
        workspace_id: &str,
        principal_id: &str,
    ) -> ServerResult<UiProfile> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        Ok(inner
            .ui_profiles
            .get(&(principal_id.to_string(), workspace_id.to_string()))
            .cloned()
            .unwrap_or_else(|| {
                UiProfile::default_for(principal_id.to_string(), workspace_id.to_string())
            }))
    }

    async fn update_ui_profile(
        &self,
        workspace_id: &str,
        principal_id: &str,
        req: UpdateUiProfileRequest,
    ) -> ServerResult<(UiProfile, Vec<SyncEnvelope>)> {
        let mut inner = self
            .inner
            .write()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        let profile = UiProfile {
            principal_id: principal_id.to_string(),
            workspace_id: workspace_id.to_string(),
            theme_name: req.theme_name,
            theme_tokens: req.theme_tokens,
            custom_css: req.custom_css,
            sidebar_width: req.sidebar_width,
            thread_width: req.thread_width,
            layout_tree: req.layout_tree,
            updated_at: Utc::now(),
        };
        inner.ui_profiles.insert(
            (principal_id.to_string(), workspace_id.to_string()),
            profile.clone(),
        );
        let env = inner.push_event(
            workspace_id,
            SyncEvent::UiProfileUpdated {
                profile: profile.clone(),
            },
        );
        Ok((profile, vec![env]))
    }

    async fn sync_pull(
        &self,
        workspace_id: &str,
        principal_id: &str,
        after_seq: i64,
        limit: u32,
    ) -> ServerResult<SyncPullResponse> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;

        let workspace = inner
            .workspaces
            .get(workspace_id)
            .cloned()
            .ok_or_else(|| ServerError::NotFound("workspace not found".to_string()))?;

        let mut principals: Vec<Principal> = inner
            .principals
            .values()
            .filter(|p| p.workspace_id == workspace_id)
            .cloned()
            .collect();
        principals.sort_by_key(|a| a.created_at);

        let mut channels: Vec<Channel> = inner
            .channels
            .values()
            .filter(|c| c.workspace_id == workspace_id)
            .cloned()
            .collect();
        channels.sort_by(|a, b| a.path.cmp(&b.path));

        let mut messages: Vec<Message> = inner
            .messages
            .values()
            .filter(|sm| !sm.deleted && sm.message.workspace_id == workspace_id)
            .map(|sm| sm.message.clone())
            .collect();
        messages.sort_by_key(|m| m.seq);

        let agent_configs: Vec<AgentConfig> = inner
            .agent_configs
            .values()
            .filter(|a| a.workspace_id == workspace_id)
            .cloned()
            .collect();

        let ui_profile = inner
            .ui_profiles
            .get(&(principal_id.to_string(), workspace_id.to_string()))
            .cloned()
            .or_else(|| {
                Some(UiProfile::default_for(
                    principal_id.to_string(),
                    workspace_id.to_string(),
                ))
            });

        let ws_events = inner
            .sync_events
            .get(workspace_id)
            .map(|list| {
                list.iter()
                    .filter(|e| e.seq > after_seq)
                    .take(limit.clamp(1, 2000) as usize)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let latest_seq = inner
            .sync_events
            .get(workspace_id)
            .and_then(|list| list.last().map(|e| e.seq))
            .unwrap_or(0);

        Ok(SyncPullResponse {
            latest_seq,
            events: ws_events,
            workspaces: vec![workspace],
            principals,
            channels,
            messages,
            agent_configs,
            ui_profile,
        })
    }

    async fn list_events_after(
        &self,
        workspace_id: &str,
        after_seq: i64,
        limit: u32,
    ) -> ServerResult<Vec<SyncEnvelope>> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        Ok(inner
            .sync_events
            .get(workspace_id)
            .map(|list| {
                list.iter()
                    .filter(|e| e.seq > after_seq)
                    .take(limit.clamp(1, 2000) as usize)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn latest_seq(&self, workspace_id: &str) -> ServerResult<i64> {
        let inner = self
            .inner
            .read()
            .map_err(|_| ServerError::Internal("store lock poisoned".to_string()))?;
        Ok(inner
            .sync_events
            .get(workspace_id)
            .and_then(|list| list.last().map(|e| e.seq))
            .unwrap_or(0))
    }
}

fn build_snippet(text: &str, byte_pos: usize, query_len: usize) -> String {
    let mut start = byte_pos.saturating_sub(32);
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (byte_pos + query_len + 64).min(text.len());
    while end < text.len() && !text.is_char_boundary(end) {
        end += 1;
    }
    text[start..end].to_string()
}

#[allow(dead_code)]
fn _assert_btreemap_used(_: BTreeMap<String, String>) {}
