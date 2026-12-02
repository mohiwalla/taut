use std::borrow::Cow;
use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use sqlx_core::migrate::{Migration, MigrationType, Migrator};
use sqlx_core::pool::{Pool, PoolOptions};
use sqlx_core::query::query;
use sqlx_core::query_scalar::query_scalar;
use sqlx_core::row::Row;
use sqlx_core::transaction::Transaction;
use sqlx_postgres::{PgRow, Postgres};
use taut_protocol::*;

use crate::error::{ServerError, ServerResult};
use crate::store::{HumanAccountRecord, SessionContext, Store};

pub type PgPool = Pool<Postgres>;
pub type PgPoolOptions = PoolOptions<Postgres>;

const MIGRATION_0001_INIT: &str = include_str!("../../migrations/0001_init.sql");

fn embedded_migrator() -> Migrator {
    let m1 = Migration::new(
        1,
        Cow::Borrowed("init"),
        MigrationType::Simple,
        Cow::Borrowed(MIGRATION_0001_INIT),
        false,
    );
    Migrator {
        migrations: Cow::Owned(vec![m1]),
        ..Migrator::DEFAULT
    }
}

pub struct PostgresStore {
    pool: PgPool,
}

impl PostgresStore {
    pub async fn connect(database_url: &str) -> ServerResult<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(16)
            .connect(database_url)
            .await?;
        Self::new(pool).await
    }

    pub async fn new(pool: PgPool) -> ServerResult<Self> {
        embedded_migrator()
            .run(&pool)
            .await
            .map_err(|e| ServerError::Internal(format!("database migration failed: {e}")))?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

async fn insert_sync_event(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: &str,
    event: SyncEvent,
) -> ServerResult<SyncEnvelope> {
    let event_json = serde_json::to_value(&event)?;
    let row = query(
        r#"
        INSERT INTO sync_events (workspace_id, event)
        VALUES ($1, $2)
        RETURNING seq, created_at
        "#,
    )
    .bind(workspace_id)
    .bind(event_json)
    .fetch_one(&mut **tx)
    .await?;

    Ok(SyncEnvelope {
        seq: row.try_get("seq")?,
        workspace_id: workspace_id.to_string(),
        timestamp: row.try_get("created_at")?,
        event,
    })
}

async fn unique_handle_tx(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: &str,
    raw: &str,
) -> ServerResult<String> {
    let base = sanitize_ltree_label(raw);
    let mut candidate = base.clone();
    let mut idx = 2u32;
    loop {
        let exists: bool = query_scalar(
            "SELECT EXISTS(SELECT 1 FROM principals WHERE workspace_id = $1 AND handle = $2)",
        )
        .bind(workspace_id)
        .bind(&candidate)
        .fetch_one(&mut **tx)
        .await?;
        if !exists {
            return Ok(candidate);
        }
        candidate = format!("{base}_{idx}");
        idx += 1;
    }
}

async fn unique_workspace_slug_tx(
    tx: &mut Transaction<'_, Postgres>,
    raw: &str,
) -> ServerResult<String> {
    let base = sanitize_ltree_label(raw).replace('_', "-");
    let mut candidate = base.clone();
    let mut idx = 2u32;
    loop {
        let exists: bool =
            query_scalar("SELECT EXISTS(SELECT 1 FROM workspaces WHERE slug = $1)")
                .bind(&candidate)
                .fetch_one(&mut **tx)
                .await?;
        if !exists {
            return Ok(candidate);
        }
        candidate = format!("{base}-{idx}");
        idx += 1;
    }
}

async fn ensure_workspace_tx(
    tx: &mut Transaction<'_, Postgres>,
    workspace_name: Option<&str>,
    server_url: &str,
) -> ServerResult<(Workspace, Vec<SyncEnvelope>)> {
    if let Some(name) = workspace_name.filter(|s| !s.trim().is_empty()) {
        return create_workspace_with_general_tx(tx, name.trim(), server_url).await;
    }
    if let Some(row) = query(
        r#"
        SELECT id, name, slug, server_url, edit_history_visible, compliance_mode, created_at
        FROM workspaces
        ORDER BY created_at ASC
        LIMIT 1
        "#,
    )
    .fetch_optional(&mut **tx)
    .await?
    {
        return Ok((row_to_workspace(&row)?, Vec::new()));
    }
    create_workspace_with_general_tx(tx, "Taut Workspace", server_url).await
}

async fn create_workspace_with_general_tx(
    tx: &mut Transaction<'_, Postgres>,
    name: &str,
    server_url: &str,
) -> ServerResult<(Workspace, Vec<SyncEnvelope>)> {
    let ws_id = new_id();
    let slug = unique_workspace_slug_tx(tx, name).await?;
    let now = Utc::now();
    query(
        r#"
        INSERT INTO workspaces (id, name, slug, server_url, edit_history_visible, compliance_mode, created_at)
        VALUES ($1, $2, $3, $4, TRUE, FALSE, $5)
        "#,
    )
    .bind(&ws_id)
    .bind(name)
    .bind(&slug)
    .bind(server_url)
    .bind(now)
    .execute(&mut **tx)
    .await?;

    let ws = Workspace {
        id: ws_id.clone(),
        name: name.to_string(),
        slug,
        server_url: server_url.to_string(),
        edit_history_visible: true,
        compliance_mode: false,
        created_at: now,
    };

    let ch_id = new_id();
    query(
        r#"
        INSERT INTO channels (id, workspace_id, parent_id, path, slug, name, topic, is_private, inherit_parent_acl, is_dm, created_at)
        VALUES ($1, $2, NULL, 'general'::ltree, 'general', 'general', $3, FALSE, TRUE, FALSE, $4)
        "#,
    )
    .bind(&ch_id)
    .bind(&ws_id)
    .bind("Workspace-wide announcements and discussion")
    .bind(now)
    .execute(&mut **tx)
    .await?;

    let general = Channel {
        id: ch_id,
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
    let env = insert_sync_event(tx, &ws_id, SyncEvent::ChannelCreated { channel: general }).await?;
    Ok((ws, vec![env]))
}

async fn insert_session_tx(
    tx: &mut Transaction<'_, Postgres>,
    principal_id: &str,
    workspace_id: &str,
    session_token: &str,
) -> ServerResult<()> {
    let now = Utc::now();
    let expires_at = now + Duration::days(30);
    query(
        r#"
        INSERT INTO sessions (token, principal_id, workspace_id, expires_at, created_at)
        VALUES ($1, $2, $3, $4, $5)
        "#,
    )
    .bind(session_token)
    .bind(principal_id)
    .bind(workspace_id)
    .bind(expires_at)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn load_reactions_for_messages(
    pool: &PgPool,
    message_ids: &[String],
) -> ServerResult<std::collections::HashMap<String, Vec<ReactionSummary>>> {
    let mut map: std::collections::HashMap<String, Vec<ReactionSummary>> =
        std::collections::HashMap::new();
    if message_ids.is_empty() {
        return Ok(map);
    }

    let rows = query(
        r#"
        SELECT message_id, emoji, principal_id
        FROM reactions
        WHERE message_id = ANY($1)
        ORDER BY created_at ASC
        "#,
    )
    .bind(message_ids)
    .fetch_all(pool)
    .await?;

    for row in rows {
        let mid: String = row.try_get("message_id")?;
        let emoji: String = row.try_get("emoji")?;
        let pid: String = row.try_get("principal_id")?;
        let entry = map.entry(mid).or_default();
        if let Some(existing) = entry.iter_mut().find(|r| r.emoji == emoji) {
            existing.principal_ids.push(pid);
            existing.count = existing.principal_ids.len() as u32;
        } else {
            entry.push(ReactionSummary {
                emoji,
                count: 1,
                principal_ids: vec![pid],
            });
        }
    }
    Ok(map)
}

async fn load_reactions_tx(
    tx: &mut Transaction<'_, Postgres>,
    message_id: &str,
) -> ServerResult<Vec<ReactionSummary>> {
    let rows = query(
        r#"
        SELECT emoji, principal_id
        FROM reactions
        WHERE message_id = $1
        ORDER BY created_at ASC
        "#,
    )
    .bind(message_id)
    .fetch_all(&mut **tx)
    .await?;

    let mut out: Vec<ReactionSummary> = Vec::new();
    for row in rows {
        let emoji: String = row.try_get("emoji")?;
        let pid: String = row.try_get("principal_id")?;
        if let Some(existing) = out.iter_mut().find(|r| r.emoji == emoji) {
            existing.principal_ids.push(pid);
            existing.count = existing.principal_ids.len() as u32;
        } else {
            out.push(ReactionSummary {
                emoji,
                count: 1,
                principal_ids: vec![pid],
            });
        }
    }
    Ok(out)
}

#[async_trait]
impl Store for PostgresStore {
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

        let mut tx = self.pool.begin().await?;
        let exists: bool =
            query_scalar("SELECT EXISTS(SELECT 1 FROM human_accounts WHERE email = $1)")
                .bind(&normalized_email)
                .fetch_one(&mut *tx)
                .await?;
        if exists {
            return Err(ServerError::Conflict(
                "an account with this email already exists".to_string(),
            ));
        }

        let (workspace, mut events) = ensure_workspace_tx(&mut tx, workspace_name, server_url).await?;
        let raw_handle = handle
            .filter(|h| !h.trim().is_empty())
            .unwrap_or_else(|| {
                if !display_name.trim().is_empty() {
                    display_name
                } else {
                    normalized_email.split('@').next().unwrap_or("member")
                }
            });
        let unique_handle = unique_handle_tx(&mut tx, &workspace.id, raw_handle).await?;
        let now = Utc::now();
        let pid = new_id();
        let clean_name = if display_name.trim().is_empty() {
            normalized_email
                .split('@')
                .next()
                .unwrap_or("Member")
                .to_string()
        } else {
            display_name.trim().to_string()
        };

        query(
            r#"
            INSERT INTO principals (id, workspace_id, kind, handle, display_name, status, metadata, created_at)
            VALUES ($1, $2, 'human', $3, $4, 'online', '{}'::jsonb, $5)
            "#,
        )
        .bind(&pid)
        .bind(&workspace.id)
        .bind(&unique_handle)
        .bind(&clean_name)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        query(
            r#"
            INSERT INTO human_accounts (id, principal_id, workspace_id, email, password_hash, created_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(new_id())
        .bind(&pid)
        .bind(&workspace.id)
        .bind(&normalized_email)
        .bind(password_hash)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        query(
            r#"
            INSERT INTO ui_profiles (principal_id, workspace_id, updated_at)
            VALUES ($1, $2, $3)
            ON CONFLICT DO NOTHING
            "#,
        )
        .bind(&pid)
        .bind(&workspace.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        insert_session_tx(&mut tx, &pid, &workspace.id, session_token).await?;

        let principal = Principal {
            id: pid,
            workspace_id: workspace.id.clone(),
            kind: PrincipalKind::Human,
            handle: unique_handle,
            display_name: clean_name,
            avatar_url: None,
            status: PresenceStatus::Online,
            status_text: None,
            metadata: serde_json::json!({}),
            created_at: now,
        };

        events.push(
            insert_sync_event(
                &mut tx,
                &workspace.id,
                SyncEvent::PrincipalUpdated {
                    principal: principal.clone(),
                },
            )
            .await?,
        );
        tx.commit().await?;

        Ok((
            AuthResponse {
                token: session_token.to_string(),
                principal,
                workspace,
            },
            events,
        ))
    }

    async fn find_human_by_email(&self, email: &str) -> ServerResult<Option<HumanAccountRecord>> {
        let normalized = email.trim().to_ascii_lowercase();
        let row = query(
            r#"
            SELECT id, principal_id, workspace_id, email, password_hash, oidc_provider, oidc_subject
            FROM human_accounts
            WHERE email = $1
            "#,
        )
        .bind(&normalized)
        .fetch_optional(&self.pool)
        .await?;

        match row {
            Some(r) => Ok(Some(HumanAccountRecord {
                id: r.try_get("id")?,
                principal_id: r.try_get("principal_id")?,
                workspace_id: r.try_get("workspace_id")?,
                email: r.try_get("email")?,
                password_hash: r.try_get("password_hash")?,
                oidc_provider: r.try_get("oidc_provider")?,
                oidc_subject: r.try_get("oidc_subject")?,
            })),
            None => Ok(None),
        }
    }

    async fn create_session(
        &self,
        principal_id: &str,
        workspace_id: &str,
        session_token: &str,
    ) -> ServerResult<AuthResponse> {
        let mut tx = self.pool.begin().await?;
        let p_row = query(
            r#"
            SELECT id, workspace_id, kind, handle, display_name, avatar_url, status, status_text, metadata, created_at
            FROM principals
            WHERE id = $1 AND workspace_id = $2
            "#,
        )
        .bind(principal_id)
        .bind(workspace_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound("principal not found".to_string()))?;

        let w_row = query(
            r#"
            SELECT id, name, slug, server_url, edit_history_visible, compliance_mode, created_at
            FROM workspaces
            WHERE id = $1
            "#,
        )
        .bind(workspace_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound("workspace not found".to_string()))?;

        insert_session_tx(&mut tx, principal_id, workspace_id, session_token).await?;
        tx.commit().await?;

        Ok(AuthResponse {
            token: session_token.to_string(),
            principal: row_to_principal(&p_row)?,
            workspace: row_to_workspace(&w_row)?,
        })
    }

    async fn get_session(&self, session_token: &str) -> ServerResult<Option<SessionContext>> {
        let row = query(
            r#"
            SELECT
                s.token AS s_token,
                p.id AS p_id, p.workspace_id AS p_workspace_id, p.kind AS p_kind,
                p.handle AS p_handle, p.display_name AS p_display_name, p.avatar_url AS p_avatar_url,
                p.status AS p_status, p.status_text AS p_status_text, p.metadata AS p_metadata,
                p.created_at AS p_created_at,
                w.id AS w_id, w.name AS w_name, w.slug AS w_slug, w.server_url AS w_server_url,
                w.edit_history_visible AS w_edit_history_visible, w.compliance_mode AS w_compliance_mode,
                w.created_at AS w_created_at
            FROM sessions s
            JOIN principals p ON p.id = s.principal_id
            JOIN workspaces w ON w.id = s.workspace_id
            WHERE s.token = $1 AND s.expires_at > NOW()
            "#,
        )
        .bind(session_token)
        .fetch_optional(&self.pool)
        .await?;

        let Some(r) = row else {
            return Ok(None);
        };

        let principal = Principal {
            id: r.try_get("p_id")?,
            workspace_id: r.try_get("p_workspace_id")?,
            kind: parse_principal_kind(&r.try_get::<String, _>("p_kind")?)?,
            handle: r.try_get("p_handle")?,
            display_name: r.try_get("p_display_name")?,
            avatar_url: r.try_get("p_avatar_url")?,
            status: parse_presence_status(&r.try_get::<String, _>("p_status")?),
            status_text: r.try_get("p_status_text")?,
            metadata: r.try_get("p_metadata")?,
            created_at: r.try_get("p_created_at")?,
        };
        let workspace = Workspace {
            id: r.try_get("w_id")?,
            name: r.try_get("w_name")?,
            slug: r.try_get("w_slug")?,
            server_url: r.try_get("w_server_url")?,
            edit_history_visible: r.try_get("w_edit_history_visible")?,
            compliance_mode: r.try_get("w_compliance_mode")?,
            created_at: r.try_get("w_created_at")?,
        };

        Ok(Some(SessionContext {
            token: r.try_get("s_token")?,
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
        query(
            r#"
            INSERT INTO magic_link_tokens (token, email, expires_at, created_at)
            VALUES ($1, $2, $3, NOW())
            "#,
        )
        .bind(token)
        .bind(&normalized)
        .bind(expires_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn consume_magic_link(&self, token: &str) -> ServerResult<Option<String>> {
        let email: Option<String> = query_scalar(
            r#"
            UPDATE magic_link_tokens
            SET consumed_at = NOW()
            WHERE token = $1 AND consumed_at IS NULL AND expires_at > NOW()
            RETURNING email
            "#,
        )
        .bind(token)
        .fetch_optional(&self.pool)
        .await?;
        Ok(email)
    }

    async fn ensure_human_by_email(
        &self,
        email: &str,
        server_url: &str,
        session_token: &str,
    ) -> ServerResult<(AuthResponse, Vec<SyncEnvelope>)> {
        let normalized = email.trim().to_ascii_lowercase();
        let mut tx = self.pool.begin().await?;

        if let Some(row) = query(
            "SELECT principal_id, workspace_id FROM human_accounts WHERE email = $1",
        )
        .bind(&normalized)
        .fetch_optional(&mut *tx)
        .await?
        {
            let pid: String = row.try_get("principal_id")?;
            let wid: String = row.try_get("workspace_id")?;
            tx.commit().await?;
            let auth = self.create_session(&pid, &wid, session_token).await?;
            return Ok((auth, Vec::new()));
        }

        let (workspace, mut events) = ensure_workspace_tx(&mut tx, None, server_url).await?;
        let default_name = normalized.split('@').next().unwrap_or("member").to_string();
        let handle = unique_handle_tx(&mut tx, &workspace.id, &default_name).await?;
        let now = Utc::now();
        let pid = new_id();

        query(
            r#"
            INSERT INTO principals (id, workspace_id, kind, handle, display_name, status, metadata, created_at)
            VALUES ($1, $2, 'human', $3, $4, 'online', '{}'::jsonb, $5)
            "#,
        )
        .bind(&pid)
        .bind(&workspace.id)
        .bind(&handle)
        .bind(&default_name)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        query(
            r#"
            INSERT INTO human_accounts (id, principal_id, workspace_id, email, created_at)
            VALUES ($1, $2, $3, $4, $5)
            "#,
        )
        .bind(new_id())
        .bind(&pid)
        .bind(&workspace.id)
        .bind(&normalized)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        query(
            "INSERT INTO ui_profiles (principal_id, workspace_id, updated_at) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        )
        .bind(&pid)
        .bind(&workspace.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        insert_session_tx(&mut tx, &pid, &workspace.id, session_token).await?;

        let principal = Principal {
            id: pid,
            workspace_id: workspace.id.clone(),
            kind: PrincipalKind::Human,
            handle,
            display_name: default_name,
            avatar_url: None,
            status: PresenceStatus::Online,
            status_text: None,
            metadata: serde_json::json!({}),
            created_at: now,
        };
        events.push(
            insert_sync_event(
                &mut tx,
                &workspace.id,
                SyncEvent::PrincipalUpdated {
                    principal: principal.clone(),
                },
            )
            .await?,
        );
        tx.commit().await?;

        Ok((
            AuthResponse {
                token: session_token.to_string(),
                principal,
                workspace,
            },
            events,
        ))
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
        let normalized = email.trim().to_ascii_lowercase();
        let mut tx = self.pool.begin().await?;

        // 1. Lookup by (oidc_provider, oidc_subject)
        if let Some(row) = query(
            "SELECT principal_id, workspace_id FROM human_accounts WHERE oidc_provider = $1 AND oidc_subject = $2",
        )
        .bind(provider)
        .bind(subject)
        .fetch_optional(&mut *tx)
        .await?
        {
            let pid: String = row.try_get("principal_id")?;
            let wid: String = row.try_get("workspace_id")?;
            query(
                "UPDATE principals SET display_name = COALESCE(NULLIF($1, ''), display_name), avatar_url = COALESCE($2, avatar_url) WHERE id = $3",
            )
            .bind(display_name.trim())
            .bind(avatar_url)
            .bind(&pid)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            let auth = self.create_session(&pid, &wid, session_token).await?;
            return Ok((auth, Vec::new()));
        }

        // 2. Link existing email account
        if let Some(row) = query(
            "SELECT principal_id, workspace_id FROM human_accounts WHERE email = $1",
        )
        .bind(&normalized)
        .fetch_optional(&mut *tx)
        .await?
        {
            let pid: String = row.try_get("principal_id")?;
            let wid: String = row.try_get("workspace_id")?;
            query(
                "UPDATE human_accounts SET oidc_provider = $1, oidc_subject = $2 WHERE email = $3",
            )
            .bind(provider)
            .bind(subject)
            .bind(&normalized)
            .execute(&mut *tx)
            .await?;
            if let Some(avatar) = avatar_url {
                query("UPDATE principals SET avatar_url = $1 WHERE id = $2")
                    .bind(avatar)
                    .bind(&pid)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            let auth = self.create_session(&pid, &wid, session_token).await?;
            return Ok((auth, Vec::new()));
        }

        // 3. Provision new OIDC user
        let (workspace, mut events) = ensure_workspace_tx(&mut tx, None, server_url).await?;
        let handle = unique_handle_tx(&mut tx, &workspace.id, display_name).await?;
        let now = Utc::now();
        let pid = new_id();
        let metadata = serde_json::json!({ "oidc_provider": provider });

        query(
            r#"
            INSERT INTO principals (id, workspace_id, kind, handle, display_name, avatar_url, status, metadata, created_at)
            VALUES ($1, $2, 'human', $3, $4, $5, 'online', $6, $7)
            "#,
        )
        .bind(&pid)
        .bind(&workspace.id)
        .bind(&handle)
        .bind(display_name.trim())
        .bind(avatar_url)
        .bind(&metadata)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        query(
            r#"
            INSERT INTO human_accounts (id, principal_id, workspace_id, email, oidc_provider, oidc_subject, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            "#,
        )
        .bind(new_id())
        .bind(&pid)
        .bind(&workspace.id)
        .bind(&normalized)
        .bind(provider)
        .bind(subject)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        query(
            "INSERT INTO ui_profiles (principal_id, workspace_id, updated_at) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        )
        .bind(&pid)
        .bind(&workspace.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        insert_session_tx(&mut tx, &pid, &workspace.id, session_token).await?;

        let principal = Principal {
            id: pid,
            workspace_id: workspace.id.clone(),
            kind: PrincipalKind::Human,
            handle,
            display_name: display_name.trim().to_string(),
            avatar_url: avatar_url.map(ToString::to_string),
            status: PresenceStatus::Online,
            status_text: None,
            metadata,
            created_at: now,
        };
        events.push(
            insert_sync_event(
                &mut tx,
                &workspace.id,
                SyncEvent::PrincipalUpdated {
                    principal: principal.clone(),
                },
            )
            .await?,
        );
        tx.commit().await?;

        Ok((
            AuthResponse {
                token: session_token.to_string(),
                principal,
                workspace,
            },
            events,
        ))
    }

    async fn get_workspace(&self, workspace_id: &str) -> ServerResult<Option<Workspace>> {
        let row = query(
            "SELECT id, name, slug, server_url, edit_history_visible, compliance_mode, created_at FROM workspaces WHERE id = $1",
        )
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_workspace).transpose()
    }

    async fn list_channels(&self, workspace_id: &str) -> ServerResult<Vec<Channel>> {
        let rows = query(
            r#"
            SELECT id, workspace_id, parent_id, path::text AS path, slug, name, topic,
                   is_private, inherit_parent_acl, is_dm, archived_at, created_at
            FROM channels
            WHERE workspace_id = $1
            ORDER BY path ASC
            "#,
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_channel).collect()
    }

    async fn get_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
    ) -> ServerResult<Option<Channel>> {
        let row = query(
            r#"
            SELECT id, workspace_id, parent_id, path::text AS path, slug, name, topic,
                   is_private, inherit_parent_acl, is_dm, archived_at, created_at
            FROM channels
            WHERE workspace_id = $1 AND id = $2
            "#,
        )
        .bind(workspace_id)
        .bind(channel_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_channel).transpose()
    }

    async fn create_channel(
        &self,
        workspace_id: &str,
        creator_id: &str,
        req: CreateChannelRequest,
    ) -> ServerResult<(Channel, Vec<SyncEnvelope>)> {
        let mut tx = self.pool.begin().await?;
        let parent_path: Option<String> = if let Some(ref pid) = req.parent_id {
            let p = query_scalar(
                "SELECT path::text FROM channels WHERE workspace_id = $1 AND id = $2",
            )
            .bind(workspace_id)
            .bind(pid)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| ServerError::NotFound(format!("parent channel '{pid}' not found")))?;
            Some(p)
        } else {
            None
        };

        let slug = sanitize_ltree_label(req.slug.as_deref().unwrap_or(&req.name));
        let path = build_channel_path(parent_path.as_deref(), &slug);
        let id = new_id();
        let now = Utc::now();

        let res = query(
            r#"
            INSERT INTO channels (id, workspace_id, parent_id, path, slug, name, topic, is_private, inherit_parent_acl, is_dm, created_at)
            VALUES ($1, $2, $3, $4::ltree, $5, $6, $7, $8, $9, $10, $11)
            "#,
        )
        .bind(&id)
        .bind(workspace_id)
        .bind(&req.parent_id)
        .bind(&path)
        .bind(&slug)
        .bind(req.name.trim())
        .bind(&req.topic)
        .bind(req.is_private)
        .bind(req.inherit_parent_acl)
        .bind(req.is_dm)
        .bind(now)
        .execute(&mut *tx)
        .await;

        if let Err(sqlx_core::Error::Database(ref db_err)) = res
            && db_err.code().as_deref() == Some("23505")
        {
            return Err(ServerError::Conflict(format!(
                "channel path '{path}' already exists"
            )));
        }
        res?;

        query(
            "INSERT INTO channel_members (channel_id, principal_id, role) VALUES ($1, $2, 'owner') ON CONFLICT DO NOTHING",
        )
        .bind(&id)
        .bind(creator_id)
        .execute(&mut *tx)
        .await?;

        let channel = Channel {
            id,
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
            created_at: now,
        };

        let env = insert_sync_event(
            &mut tx,
            workspace_id,
            SyncEvent::ChannelCreated {
                channel: channel.clone(),
            },
        )
        .await?;
        tx.commit().await?;
        Ok((channel, vec![env]))
    }

    async fn move_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        new_parent_id: Option<&str>,
    ) -> ServerResult<(Channel, Vec<SyncEnvelope>)> {
        let mut tx = self.pool.begin().await?;
        let target_row = query(
            r#"
            SELECT id, workspace_id, parent_id, path::text AS path, slug, name, topic,
                   is_private, inherit_parent_acl, is_dm, archived_at, created_at
            FROM channels
            WHERE workspace_id = $1 AND id = $2
            FOR UPDATE
            "#,
        )
        .bind(workspace_id)
        .bind(channel_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound(format!("channel '{channel_id}' not found")))?;
        let target = row_to_channel(&target_row)?;

        let new_parent_path: Option<String> = if let Some(pid) = new_parent_id {
            let p_path: String = query_scalar(
                "SELECT path::text FROM channels WHERE workspace_id = $1 AND id = $2",
            )
            .bind(workspace_id)
            .bind(pid)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| {
                ServerError::NotFound(format!("new parent channel '{pid}' not found"))
            })?;

            let is_cycle: bool = query_scalar("SELECT $1::ltree <@ $2::ltree")
                .bind(&p_path)
                .bind(&target.path)
                .fetch_one(&mut *tx)
                .await?;
            if is_cycle {
                return Err(ServerError::BadRequest(
                    "cannot move a channel under itself or one of its descendants".to_string(),
                ));
            }
            Some(p_path)
        } else {
            None
        };

        let new_path = build_channel_path(new_parent_path.as_deref(), &target.slug);

        let updated_target_row = query(
            r#"
            UPDATE channels
            SET parent_id = $1, path = $2::ltree
            WHERE workspace_id = $3 AND id = $4
            RETURNING id, workspace_id, parent_id, path::text AS path, slug, name, topic,
                      is_private, inherit_parent_acl, is_dm, archived_at, created_at
            "#,
        )
        .bind(new_parent_id)
        .bind(&new_path)
        .bind(workspace_id)
        .bind(channel_id)
        .fetch_one(&mut *tx)
        .await?;
        let updated_target = row_to_channel(&updated_target_row)?;

        // Rewrite all descendant ltree paths atomically using Postgres <@, subpath, and nlevel
        let desc_rows = query(
            r#"
            UPDATE channels
            SET path = ($1::ltree || subpath(path, nlevel($2::ltree)))
            WHERE workspace_id = $3 AND path <@ $2::ltree AND id <> $4
            RETURNING id, workspace_id, parent_id, path::text AS path, slug, name, topic,
                      is_private, inherit_parent_acl, is_dm, archived_at, created_at
            "#,
        )
        .bind(&new_path)
        .bind(&target.path)
        .bind(workspace_id)
        .bind(channel_id)
        .fetch_all(&mut *tx)
        .await?;

        let mut events = vec![
            insert_sync_event(
                &mut tx,
                workspace_id,
                SyncEvent::ChannelUpdated {
                    channel: updated_target.clone(),
                },
            )
            .await?,
        ];

        for row in &desc_rows {
            let ch = row_to_channel(row)?;
            events.push(
                insert_sync_event(&mut tx, workspace_id, SyncEvent::ChannelUpdated { channel: ch })
                    .await?,
            );
        }

        tx.commit().await?;
        Ok((updated_target, events))
    }

    async fn delete_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        strategy: ChannelDeleteStrategy,
    ) -> ServerResult<(Vec<ChannelId>, Vec<SyncEnvelope>)> {
        let mut tx = self.pool.begin().await?;
        let target_row = query(
            r#"
            SELECT id, workspace_id, parent_id, path::text AS path, slug, name, topic,
                   is_private, inherit_parent_acl, is_dm, archived_at, created_at
            FROM channels
            WHERE workspace_id = $1 AND id = $2
            FOR UPDATE
            "#,
        )
        .bind(workspace_id)
        .bind(channel_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound(format!("channel '{channel_id}' not found")))?;
        let target = row_to_channel(&target_row)?;

        let mut affected = Vec::new();
        let mut events = Vec::new();

        match strategy {
            ChannelDeleteStrategy::Cascade => {
                let deleted_ids: Vec<String> = query_scalar(
                    r#"
                    DELETE FROM channels
                    WHERE workspace_id = $1 AND path <@ $2::ltree
                    RETURNING id
                    "#,
                )
                .bind(workspace_id)
                .bind(&target.path)
                .fetch_all(&mut *tx)
                .await?;
                affected = deleted_ids;
            }
            ChannelDeleteStrategy::ReparentToParent => {
                let grandparent_path: Option<String> = if let Some(ref gpid) = target.parent_id {
                    query_scalar(
                        "SELECT path::text FROM channels WHERE workspace_id = $1 AND id = $2",
                    )
                    .bind(workspace_id)
                    .bind(gpid)
                    .fetch_optional(&mut *tx)
                    .await?
                } else {
                    None
                };

                query(
                    "UPDATE channels SET parent_id = $1 WHERE workspace_id = $2 AND parent_id = $3",
                )
                .bind(&target.parent_id)
                .bind(workspace_id)
                .bind(&target.id)
                .execute(&mut *tx)
                .await?;

                let reparented_rows = if let Some(gp) = grandparent_path {
                    query(
                        r#"
                        UPDATE channels
                        SET path = ($1::ltree || subpath(path, nlevel($2::ltree)))
                        WHERE workspace_id = $3 AND path <@ $2::ltree AND id <> $4
                        RETURNING id, workspace_id, parent_id, path::text AS path, slug, name, topic,
                                  is_private, inherit_parent_acl, is_dm, archived_at, created_at
                        "#,
                    )
                    .bind(&gp)
                    .bind(&target.path)
                    .bind(workspace_id)
                    .bind(&target.id)
                    .fetch_all(&mut *tx)
                    .await?
                } else {
                    query(
                        r#"
                        UPDATE channels
                        SET path = subpath(path, nlevel($1::ltree))
                        WHERE workspace_id = $2 AND path <@ $1::ltree AND id <> $3
                        RETURNING id, workspace_id, parent_id, path::text AS path, slug, name, topic,
                                  is_private, inherit_parent_acl, is_dm, archived_at, created_at
                        "#,
                    )
                    .bind(&target.path)
                    .bind(workspace_id)
                    .bind(&target.id)
                    .fetch_all(&mut *tx)
                    .await?
                };

                query("DELETE FROM channels WHERE workspace_id = $1 AND id = $2")
                    .bind(workspace_id)
                    .bind(&target.id)
                    .execute(&mut *tx)
                    .await?;

                affected.push(target.id.clone());
                for row in &reparented_rows {
                    let ch = row_to_channel(row)?;
                    affected.push(ch.id.clone());
                    events.push(
                        insert_sync_event(
                            &mut tx,
                            workspace_id,
                            SyncEvent::ChannelUpdated { channel: ch },
                        )
                        .await?,
                    );
                }
            }
        }

        events.push(
            insert_sync_event(
                &mut tx,
                workspace_id,
                SyncEvent::ChannelDeleted {
                    channel_id: target.id,
                    strategy,
                    affected_channel_ids: affected.clone(),
                },
            )
            .await?,
        );
        tx.commit().await?;
        Ok((affected, events))
    }

    async fn list_messages(
        &self,
        workspace_id: &str,
        channel_id: &str,
        list_query: ListMessagesQuery,
    ) -> ServerResult<Vec<Message>> {
        let limit = i64::from(list_query.limit.unwrap_or(100).clamp(1, 500));
        let rows = match &list_query.thread_root_id {
            Some(root_id) => {
                query(
                    r#"
                    SELECT id, workspace_id, channel_id, thread_root_id, author_id, seq,
                           client_nonce, blocks, reply_count, latest_reply_at, edited_at, created_at
                    FROM messages
                    WHERE workspace_id = $1 AND channel_id = $2 AND deleted_at IS NULL
                      AND thread_root_id = $3
                      AND ($4::bigint IS NULL OR seq < $4)
                    ORDER BY seq DESC
                    LIMIT $5
                    "#,
                )
                .bind(workspace_id)
                .bind(channel_id)
                .bind(root_id)
                .bind(list_query.before_seq)
                .bind(limit)
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                query(
                    r#"
                    SELECT id, workspace_id, channel_id, thread_root_id, author_id, seq,
                           client_nonce, blocks, reply_count, latest_reply_at, edited_at, created_at
                    FROM messages
                    WHERE workspace_id = $1 AND channel_id = $2 AND deleted_at IS NULL
                      AND thread_root_id IS NULL
                      AND ($3::bigint IS NULL OR seq < $3)
                    ORDER BY seq DESC
                    LIMIT $4
                    "#,
                )
                .bind(workspace_id)
                .bind(channel_id)
                .bind(list_query.before_seq)
                .bind(limit)
                .fetch_all(&self.pool)
                .await?
            }
        };

        let mut messages: Vec<Message> = rows
            .iter()
            .map(row_to_message)
            .collect::<ServerResult<Vec<_>>>()?;
        messages.reverse();

        let ids: Vec<String> = messages.iter().map(|m| m.id.clone()).collect();
        let mut reactions_map = load_reactions_for_messages(&self.pool, &ids).await?;
        for m in &mut messages {
            if let Some(rx) = reactions_map.remove(&m.id) {
                m.reactions = rx;
            }
        }
        Ok(messages)
    }

    async fn get_message(
        &self,
        workspace_id: &str,
        message_id: &str,
    ) -> ServerResult<Option<Message>> {
        let row = query(
            r#"
            SELECT id, workspace_id, channel_id, thread_root_id, author_id, seq,
                   client_nonce, blocks, reply_count, latest_reply_at, edited_at, created_at
            FROM messages
            WHERE workspace_id = $1 AND id = $2 AND deleted_at IS NULL
            "#,
        )
        .bind(workspace_id)
        .bind(message_id)
        .fetch_optional(&self.pool)
        .await?;

        let Some(r) = row else {
            return Ok(None);
        };
        let mut msg = row_to_message(&r)?;
        let mut rx = load_reactions_for_messages(&self.pool, std::slice::from_ref(&msg.id)).await?;
        if let Some(list) = rx.remove(&msg.id) {
            msg.reactions = list;
        }
        Ok(Some(msg))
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

        let mut tx = self.pool.begin().await?;
        let ch_exists: bool = query_scalar(
            "SELECT EXISTS(SELECT 1 FROM channels WHERE workspace_id = $1 AND id = $2)",
        )
        .bind(workspace_id)
        .bind(&req.channel_id)
        .fetch_one(&mut *tx)
        .await?;
        if !ch_exists {
            return Err(ServerError::NotFound(format!(
                "channel '{}' not found",
                req.channel_id
            )));
        }

        let seq: i64 = query_scalar("SELECT nextval('sync_events_seq_seq')")
            .fetch_one(&mut *tx)
            .await?;
        let id = new_id();
        let now = Utc::now();
        let plain_text = extract_blocks_plain_text(&req.blocks);
        let blocks_json = serde_json::to_value(&req.blocks)?;

        query(
            r#"
            INSERT INTO messages (id, workspace_id, channel_id, thread_root_id, author_id, seq, client_nonce, blocks, plain_text, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            "#,
        )
        .bind(&id)
        .bind(workspace_id)
        .bind(&req.channel_id)
        .bind(&req.thread_root_id)
        .bind(author_id)
        .bind(seq)
        .bind(&req.client_nonce)
        .bind(&blocks_json)
        .bind(&plain_text)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        let message = Message {
            id,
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

        let mut events = Vec::new();
        if let Some(ref root_id) = req.thread_root_id
            && let Some(root_row) = query(
                r#"
                UPDATE messages
                SET reply_count = reply_count + 1, latest_reply_at = $1
                WHERE workspace_id = $2 AND id = $3 AND deleted_at IS NULL
                RETURNING id, workspace_id, channel_id, thread_root_id, author_id, seq,
                          client_nonce, blocks, reply_count, latest_reply_at, edited_at, created_at
                "#,
            )
            .bind(now)
            .bind(workspace_id)
            .bind(root_id)
            .fetch_optional(&mut *tx)
            .await?
        {
            let mut root_msg = row_to_message(&root_row)?;
            root_msg.reactions = load_reactions_tx(&mut tx, &root_msg.id).await?;
            events.push(
                insert_sync_event(
                    &mut tx,
                    workspace_id,
                    SyncEvent::MessageUpdated { message: root_msg },
                )
                .await?,
            );
        }

        events.push(
            insert_sync_event(
                &mut tx,
                workspace_id,
                SyncEvent::MessageCreated {
                    message: message.clone(),
                },
            )
            .await?,
        );
        tx.commit().await?;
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

        let mut tx = self.pool.begin().await?;
        let edit_history_visible: bool =
            query_scalar("SELECT edit_history_visible FROM workspaces WHERE id = $1")
                .bind(workspace_id)
                .fetch_one(&mut *tx)
                .await?;

        let prev_row = query(
            "SELECT blocks FROM messages WHERE workspace_id = $1 AND id = $2 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(workspace_id)
        .bind(message_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound(format!("message '{message_id}' not found")))?;
        let prev_blocks: serde_json::Value = prev_row.try_get("blocks")?;

        let now = Utc::now();
        if edit_history_visible {
            query(
                r#"
                INSERT INTO message_revisions (id, message_id, blocks, edited_by, edited_at)
                VALUES ($1, $2, $3, $4, $5)
                "#,
            )
            .bind(new_id())
            .bind(message_id)
            .bind(&prev_blocks)
            .bind(editor_id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }

        let plain_text = extract_blocks_plain_text(&blocks);
        let blocks_json = serde_json::to_value(&blocks)?;
        let updated_row = query(
            r#"
            UPDATE messages
            SET blocks = $1, plain_text = $2, edited_at = $3
            WHERE workspace_id = $4 AND id = $5
            RETURNING id, workspace_id, channel_id, thread_root_id, author_id, seq,
                      client_nonce, blocks, reply_count, latest_reply_at, edited_at, created_at
            "#,
        )
        .bind(&blocks_json)
        .bind(&plain_text)
        .bind(now)
        .bind(workspace_id)
        .bind(message_id)
        .fetch_one(&mut *tx)
        .await?;

        let mut message = row_to_message(&updated_row)?;
        message.reactions = load_reactions_tx(&mut tx, &message.id).await?;
        let env = insert_sync_event(
            &mut tx,
            workspace_id,
            SyncEvent::MessageUpdated {
                message: message.clone(),
            },
        )
        .await?;
        tx.commit().await?;
        Ok((message, vec![env]))
    }

    async fn list_message_revisions(
        &self,
        workspace_id: &str,
        message_id: &str,
    ) -> ServerResult<Vec<MessageRevision>> {
        let visible: bool =
            query_scalar("SELECT edit_history_visible FROM workspaces WHERE id = $1")
                .bind(workspace_id)
                .fetch_optional(&self.pool)
                .await?
                .unwrap_or(false);
        if !visible {
            return Ok(Vec::new());
        }
        let rows = query(
            r#"
            SELECT r.id, r.message_id, r.blocks, r.edited_by, r.edited_at
            FROM message_revisions r
            JOIN messages m ON m.id = r.message_id
            WHERE m.workspace_id = $1 AND r.message_id = $2
            ORDER BY r.edited_at ASC
            "#,
        )
        .bind(workspace_id)
        .bind(message_id)
        .fetch_all(&self.pool)
        .await?;

        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let blocks_val: serde_json::Value = r.try_get("blocks")?;
            out.push(MessageRevision {
                id: r.try_get("id")?,
                message_id: r.try_get("message_id")?,
                blocks: serde_json::from_value(blocks_val)?,
                edited_by: r.try_get("edited_by")?,
                edited_at: r.try_get("edited_at")?,
            });
        }
        Ok(out)
    }

    async fn delete_message(
        &self,
        workspace_id: &str,
        _actor_id: &str,
        message_id: &str,
    ) -> ServerResult<(bool, Vec<SyncEnvelope>)> {
        let mut tx = self.pool.begin().await?;
        let compliance_mode: bool =
            query_scalar("SELECT compliance_mode FROM workspaces WHERE id = $1")
                .bind(workspace_id)
                .fetch_one(&mut *tx)
                .await?;

        let row = query(
            "SELECT channel_id, thread_root_id FROM messages WHERE workspace_id = $1 AND id = $2 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(workspace_id)
        .bind(message_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound(format!("message '{message_id}' not found")))?;

        let channel_id: String = row.try_get("channel_id")?;
        let thread_root_id: Option<String> = row.try_get("thread_root_id")?;
        let purged = !compliance_mode;

        if purged {
            query("DELETE FROM messages WHERE workspace_id = $1 AND id = $2")
                .bind(workspace_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await?;
        } else {
            query(
                "UPDATE messages SET deleted_at = NOW() WHERE workspace_id = $1 AND id = $2",
            )
            .bind(workspace_id)
            .bind(message_id)
            .execute(&mut *tx)
            .await?;
        }

        let mut events = Vec::new();
        if let Some(ref root_id) = thread_root_id
            && let Some(root_row) = query(
                r#"
                UPDATE messages
                SET reply_count = GREATEST(reply_count - 1, 0)
                WHERE workspace_id = $1 AND id = $2 AND deleted_at IS NULL
                RETURNING id, workspace_id, channel_id, thread_root_id, author_id, seq,
                          client_nonce, blocks, reply_count, latest_reply_at, edited_at, created_at
                "#,
            )
            .bind(workspace_id)
            .bind(root_id)
            .fetch_optional(&mut *tx)
            .await?
        {
            let mut root_msg = row_to_message(&root_row)?;
            root_msg.reactions = load_reactions_tx(&mut tx, &root_msg.id).await?;
            events.push(
                insert_sync_event(
                    &mut tx,
                    workspace_id,
                    SyncEvent::MessageUpdated { message: root_msg },
                )
                .await?,
            );
        }

        events.push(
            insert_sync_event(
                &mut tx,
                workspace_id,
                SyncEvent::MessageDeleted {
                    message_id: message_id.to_string(),
                    channel_id,
                    thread_root_id,
                    purged,
                },
            )
            .await?,
        );
        tx.commit().await?;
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

        let mut tx = self.pool.begin().await?;
        let msg_row = query(
            r#"
            SELECT id, workspace_id, channel_id, thread_root_id, author_id, seq,
                   client_nonce, blocks, reply_count, latest_reply_at, edited_at, created_at
            FROM messages
            WHERE workspace_id = $1 AND id = $2 AND deleted_at IS NULL
            "#,
        )
        .bind(workspace_id)
        .bind(message_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound(format!("message '{message_id}' not found")))?;

        let deleted = query(
            "DELETE FROM reactions WHERE message_id = $1 AND principal_id = $2 AND emoji = $3",
        )
        .bind(message_id)
        .bind(principal_id)
        .bind(trimmed)
        .execute(&mut *tx)
        .await?
        .rows_affected();

        if deleted == 0 {
            query(
                "INSERT INTO reactions (message_id, principal_id, emoji) VALUES ($1, $2, $3)",
            )
            .bind(message_id)
            .bind(principal_id)
            .bind(trimmed)
            .execute(&mut *tx)
            .await?;
        }

        let mut message = row_to_message(&msg_row)?;
        message.reactions = load_reactions_tx(&mut tx, message_id).await?;
        let env = insert_sync_event(
            &mut tx,
            workspace_id,
            SyncEvent::ReactionUpdated {
                message_id: message.id.clone(),
                channel_id: message.channel_id.clone(),
                reactions: message.reactions.clone(),
            },
        )
        .await?;
        tx.commit().await?;
        Ok((message, vec![env]))
    }

    async fn search_messages(
        &self,
        workspace_id: &str,
        search_query: SearchQuery,
    ) -> ServerResult<Vec<SearchHit>> {
        let q = search_query.q.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let like_pattern = format!("%{q}%");
        let limit = i64::from(search_query.limit.unwrap_or(50).clamp(1, 200));

        let rows = query(
            r#"
            SELECT
                m.id, m.workspace_id, m.channel_id, m.thread_root_id, m.author_id, m.seq,
                m.client_nonce, m.blocks, m.reply_count, m.latest_reply_at, m.edited_at, m.created_at,
                c.name AS channel_name, c.path::text AS channel_path,
                COALESCE(ts_headline('english', m.plain_text, plainto_tsquery('english', $2)), LEFT(m.plain_text, 120)) AS snippet,
                (COALESCE(ts_rank(to_tsvector('english', m.plain_text), plainto_tsquery('english', $2)), 0)::float8 + 0.1) AS rank
            FROM messages m
            JOIN channels c ON c.id = m.channel_id
            WHERE m.workspace_id = $1
              AND m.deleted_at IS NULL
              AND ($4::text IS NULL OR m.channel_id = $4)
              AND (
                  to_tsvector('english', m.plain_text) @@ plainto_tsquery('english', $2)
                  OR m.plain_text ILIKE $3
              )
            ORDER BY rank DESC, m.seq DESC
            LIMIT $5
            "#,
        )
        .bind(workspace_id)
        .bind(q)
        .bind(&like_pattern)
        .bind(&search_query.channel_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;

        let mut hits = Vec::with_capacity(rows.len());
        let mut ids = Vec::with_capacity(rows.len());
        for r in &rows {
            let msg = row_to_message(r)?;
            ids.push(msg.id.clone());
            hits.push(SearchHit {
                message: msg,
                channel_name: r.try_get("channel_name")?,
                channel_path: r.try_get("channel_path")?,
                snippet: r.try_get("snippet")?,
                rank: r.try_get("rank")?,
            });
        }

        let mut rx_map = load_reactions_for_messages(&self.pool, &ids).await?;
        for hit in &mut hits {
            if let Some(rx) = rx_map.remove(&hit.message.id) {
                hit.message.reactions = rx;
            }
        }
        Ok(hits)
    }

    async fn create_attachment(&self, record: AttachmentRecord) -> ServerResult<AttachmentRecord> {
        query(
            r#"
            INSERT INTO attachments (id, workspace_id, channel_id, uploaded_by, filename, mime_type, size_bytes, storage_key, sha256, url, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
        )
        .bind(&record.id)
        .bind(&record.workspace_id)
        .bind(&record.channel_id)
        .bind(&record.uploaded_by)
        .bind(&record.filename)
        .bind(&record.mime_type)
        .bind(record.size_bytes as i64)
        .bind(&record.storage_key)
        .bind(&record.sha256)
        .bind(&record.url)
        .bind(record.created_at)
        .execute(&self.pool)
        .await?;
        Ok(record)
    }

    async fn get_attachment_by_id(
        &self,
        attachment_id: &str,
    ) -> ServerResult<Option<AttachmentRecord>> {
        let row = query(
            r#"
            SELECT id, workspace_id, channel_id, uploaded_by, filename, mime_type, size_bytes, storage_key, sha256, url, created_at
            FROM attachments
            WHERE id = $1
            "#,
        )
        .bind(attachment_id)
        .fetch_optional(&self.pool)
        .await?;

        let Some(r) = row else {
            return Ok(None);
        };
        let size_i64: i64 = r.try_get("size_bytes")?;
        Ok(Some(AttachmentRecord {
            id: r.try_get("id")?,
            workspace_id: r.try_get("workspace_id")?,
            channel_id: r.try_get("channel_id")?,
            uploaded_by: r.try_get("uploaded_by")?,
            filename: r.try_get("filename")?,
            mime_type: r.try_get("mime_type")?,
            size_bytes: size_i64.max(0) as u64,
            storage_key: r.try_get("storage_key")?,
            sha256: r.try_get("sha256")?,
            url: r.try_get("url")?,
            created_at: r.try_get("created_at")?,
        }))
    }

    async fn register_agent(
        &self,
        workspace_id: &str,
        owner_id: &str,
        req: RegisterAgentRequest,
    ) -> ServerResult<((Principal, AgentConfig), Vec<SyncEnvelope>)> {
        let mut tx = self.pool.begin().await?;
        let handle = unique_handle_tx(&mut tx, workspace_id, &req.handle).await?;
        let pid = new_id();
        let now = Utc::now();
        let metadata = serde_json::json!({
            "harness": req.harness,
            "execution_mode": req.execution_mode,
        });
        let exec_mode_str = enum_to_snake(&req.execution_mode)?;
        let harness_str = enum_to_snake(&req.harness)?;
        let caps_json = serde_json::to_value(&req.capabilities)?;

        query(
            r#"
            INSERT INTO principals (id, workspace_id, kind, handle, display_name, status, status_text, metadata, created_at)
            VALUES ($1, $2, 'agent', $3, $4, 'online', $5, $6, $7)
            "#,
        )
        .bind(&pid)
        .bind(workspace_id)
        .bind(&handle)
        .bind(&req.display_name)
        .bind(&req.model)
        .bind(&metadata)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        query(
            r#"
            INSERT INTO agent_configs (principal_id, workspace_id, owner_principal_id, execution_mode, harness, model, capabilities, endpoint_url, command)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            "#,
        )
        .bind(&pid)
        .bind(workspace_id)
        .bind(owner_id)
        .bind(&exec_mode_str)
        .bind(&harness_str)
        .bind(&req.model)
        .bind(&caps_json)
        .bind(&req.endpoint_url)
        .bind(&req.command)
        .execute(&mut *tx)
        .await?;

        let principal = Principal {
            id: pid.clone(),
            workspace_id: workspace_id.to_string(),
            kind: PrincipalKind::Agent,
            handle,
            display_name: req.display_name,
            avatar_url: None,
            status: PresenceStatus::Online,
            status_text: req.model.clone(),
            metadata,
            created_at: now,
        };
        let config = AgentConfig {
            principal_id: pid,
            workspace_id: workspace_id.to_string(),
            owner_principal_id: owner_id.to_string(),
            execution_mode: req.execution_mode,
            harness: req.harness,
            model: req.model,
            capabilities: req.capabilities,
            endpoint_url: req.endpoint_url,
            command: req.command,
        };

        let env = insert_sync_event(
            &mut tx,
            workspace_id,
            SyncEvent::PrincipalUpdated {
                principal: principal.clone(),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(((principal, config), vec![env]))
    }

    async fn start_agent_run(
        &self,
        workspace_id: &str,
        triggered_by: &str,
        req: StartAgentRunRequest,
    ) -> ServerResult<(AgentRun, Vec<SyncEnvelope>)> {
        let mut tx = self.pool.begin().await?;
        let cfg_row = query(
            "SELECT execution_mode, harness FROM agent_configs WHERE workspace_id = $1 AND principal_id = $2",
        )
        .bind(workspace_id)
        .bind(&req.agent_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound(format!("agent '{}' not found", req.agent_id)))?;

        let exec_str: String = cfg_row.try_get("execution_mode")?;
        let harness_str: String = cfg_row.try_get("harness")?;
        let execution_mode: AgentExecutionMode = snake_to_enum(&exec_str)?;
        let harness: AgentHarnessKind = snake_to_enum(&harness_str)?;

        let run_id = new_id();
        let now = Utc::now();
        query(
            r#"
            INSERT INTO agent_runs (id, workspace_id, agent_id, channel_id, thread_root_id, triggered_by, execution_mode, harness, status, prompt, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'running', $9, $10, $10)
            "#,
        )
        .bind(&run_id)
        .bind(workspace_id)
        .bind(&req.agent_id)
        .bind(&req.channel_id)
        .bind(&req.thread_root_id)
        .bind(triggered_by)
        .bind(&exec_str)
        .bind(&harness_str)
        .bind(&req.prompt)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        let run = AgentRun {
            id: run_id.clone(),
            workspace_id: workspace_id.to_string(),
            agent_id: req.agent_id,
            channel_id: req.channel_id,
            thread_root_id: req.thread_root_id,
            triggered_by: triggered_by.to_string(),
            execution_mode,
            harness,
            status: AgentRunStatus::Running,
            harness_session_ref: None,
            prompt: req.prompt.clone(),
            created_at: now,
            updated_at: now,
        };

        let evt_id = new_id();
        let evt_payload = serde_json::json!({ "prompt": req.prompt });
        query(
            "INSERT INTO agent_run_events (id, run_id, seq, kind, payload, created_at) VALUES ($1, $2, 1, 'started', $3, $4)",
        )
        .bind(&evt_id)
        .bind(&run_id)
        .bind(&evt_payload)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        let run_evt = AgentRunEvent {
            id: evt_id,
            run_id,
            seq: 1,
            kind: AgentRunEventKind::Started,
            payload: evt_payload,
            created_at: now,
        };

        let events = vec![
            insert_sync_event(
                &mut tx,
                workspace_id,
                SyncEvent::AgentRunUpdated { run: run.clone() },
            )
            .await?,
            insert_sync_event(
                &mut tx,
                workspace_id,
                SyncEvent::AgentRunEventAdded { event: run_evt },
            )
            .await?,
        ];
        tx.commit().await?;
        Ok((run, events))
    }

    async fn decide_approval(
        &self,
        workspace_id: &str,
        decided_by: &str,
        req: ApprovalDecisionRequest,
    ) -> ServerResult<(Option<Message>, Vec<SyncEnvelope>)> {
        let mut tx = self.pool.begin().await?;
        let now = Utc::now();
        let next_status = if req.approved {
            ApprovalStatus::Approved
        } else {
            ApprovalStatus::Denied
        };

        // Locate message containing the matching approval_card block
        let rows = query(
            r#"
            SELECT id, workspace_id, channel_id, thread_root_id, author_id, seq,
                   client_nonce, blocks, reply_count, latest_reply_at, edited_at, created_at
            FROM messages
            WHERE workspace_id = $1 AND deleted_at IS NULL
              AND blocks @> $2::jsonb
            ORDER BY seq DESC
            LIMIT 10
            "#,
        )
        .bind(workspace_id)
        .bind(serde_json::json!([{ "type": "approval_card", "approval_id": req.approval_id }]))
        .fetch_all(&mut *tx)
        .await?;

        let mut updated_message: Option<Message> = None;
        for r in &rows {
            let mut msg = row_to_message(r)?;
            let mut matched = false;
            for block in &mut msg.blocks {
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
                msg.edited_at = Some(now);
                let blocks_json = serde_json::to_value(&msg.blocks)?;
                let plain_text = extract_blocks_plain_text(&msg.blocks);
                query(
                    "UPDATE messages SET blocks = $1, plain_text = $2, edited_at = $3 WHERE id = $4",
                )
                .bind(&blocks_json)
                .bind(&plain_text)
                .bind(now)
                .bind(&msg.id)
                .execute(&mut *tx)
                .await?;
                msg.reactions = load_reactions_tx(&mut tx, &msg.id).await?;
                updated_message = Some(msg);
                break;
            }
        }

        let mut events = Vec::new();
        let next_run_status_str = if req.approved { "running" } else { "cancelled" };
        if let Some(run_row) = query(
            r#"
            UPDATE agent_runs
            SET status = $1, updated_at = $2
            WHERE workspace_id = $3 AND id = $4
            RETURNING id, workspace_id, agent_id, channel_id, thread_root_id, triggered_by,
                      execution_mode, harness, status, harness_session_ref, prompt, created_at, updated_at
            "#,
        )
        .bind(next_run_status_str)
        .bind(now)
        .bind(workspace_id)
        .bind(&req.run_id)
        .fetch_optional(&mut *tx)
        .await?
        {
            let updated_run = row_to_agent_run(&run_row)?;
            let next_seq: i64 = query_scalar(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM agent_run_events WHERE run_id = $1",
            )
            .bind(&req.run_id)
            .fetch_one(&mut *tx)
            .await?;
            let evt_id = new_id();
            let payload = serde_json::json!({
                "approval_id": req.approval_id,
                "approved": req.approved,
                "decided_by": decided_by,
                "comment": req.comment,
            });
            query(
                "INSERT INTO agent_run_events (id, run_id, seq, kind, payload, created_at) VALUES ($1, $2, $3, 'approval_decided', $4, $5)",
            )
            .bind(&evt_id)
            .bind(&req.run_id)
            .bind(next_seq)
            .bind(&payload)
            .bind(now)
            .execute(&mut *tx)
            .await?;

            let run_evt = AgentRunEvent {
                id: evt_id,
                run_id: req.run_id.clone(),
                seq: next_seq,
                kind: AgentRunEventKind::ApprovalDecided,
                payload,
                created_at: now,
            };
            events.push(
                insert_sync_event(
                    &mut tx,
                    workspace_id,
                    SyncEvent::AgentRunUpdated { run: updated_run },
                )
                .await?,
            );
            events.push(
                insert_sync_event(
                    &mut tx,
                    workspace_id,
                    SyncEvent::AgentRunEventAdded { event: run_evt },
                )
                .await?,
            );
        }

        if let Some(ref msg) = updated_message {
            events.push(
                insert_sync_event(
                    &mut tx,
                    workspace_id,
                    SyncEvent::MessageUpdated {
                        message: msg.clone(),
                    },
                )
                .await?,
            );
        }

        tx.commit().await?;
        Ok((updated_message, events))
    }

    async fn get_ui_profile(
        &self,
        workspace_id: &str,
        principal_id: &str,
    ) -> ServerResult<UiProfile> {
        let row = query(
            r#"
            SELECT principal_id, workspace_id, theme_name, theme_tokens, custom_css, sidebar_width, thread_width, layout_tree, updated_at
            FROM ui_profiles
            WHERE principal_id = $1 AND workspace_id = $2
            "#,
        )
        .bind(principal_id)
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?;

        match row {
            Some(r) => row_to_ui_profile(&r),
            None => Ok(UiProfile::default_for(
                principal_id.to_string(),
                workspace_id.to_string(),
            )),
        }
    }

    async fn update_ui_profile(
        &self,
        workspace_id: &str,
        principal_id: &str,
        req: UpdateUiProfileRequest,
    ) -> ServerResult<(UiProfile, Vec<SyncEnvelope>)> {
        let mut tx = self.pool.begin().await?;
        let now = Utc::now();
        let tokens_json = serde_json::to_value(&req.theme_tokens)?;
        let layout_json = req
            .layout_tree
            .as_ref()
            .map(serde_json::to_value)
            .transpose()?;

        query(
            r#"
            INSERT INTO ui_profiles (principal_id, workspace_id, theme_name, theme_tokens, custom_css, sidebar_width, thread_width, layout_tree, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            ON CONFLICT (principal_id, workspace_id)
            DO UPDATE SET
                theme_name = EXCLUDED.theme_name,
                theme_tokens = EXCLUDED.theme_tokens,
                custom_css = EXCLUDED.custom_css,
                sidebar_width = EXCLUDED.sidebar_width,
                thread_width = EXCLUDED.thread_width,
                layout_tree = EXCLUDED.layout_tree,
                updated_at = EXCLUDED.updated_at
            "#,
        )
        .bind(principal_id)
        .bind(workspace_id)
        .bind(&req.theme_name)
        .bind(&tokens_json)
        .bind(&req.custom_css)
        .bind(req.sidebar_width as i32)
        .bind(req.thread_width as i32)
        .bind(&layout_json)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        let profile = UiProfile {
            principal_id: principal_id.to_string(),
            workspace_id: workspace_id.to_string(),
            theme_name: req.theme_name,
            theme_tokens: req.theme_tokens,
            custom_css: req.custom_css,
            sidebar_width: req.sidebar_width,
            thread_width: req.thread_width,
            layout_tree: req.layout_tree,
            updated_at: now,
        };
        let env = insert_sync_event(
            &mut tx,
            workspace_id,
            SyncEvent::UiProfileUpdated {
                profile: profile.clone(),
            },
        )
        .await?;
        tx.commit().await?;
        Ok((profile, vec![env]))
    }

    async fn sync_pull(
        &self,
        workspace_id: &str,
        principal_id: &str,
        after_seq: i64,
        limit: u32,
    ) -> ServerResult<SyncPullResponse> {
        let workspace = self
            .get_workspace(workspace_id)
            .await?
            .ok_or_else(|| ServerError::NotFound("workspace not found".to_string()))?;

        let p_rows = query(
            r#"
            SELECT id, workspace_id, kind, handle, display_name, avatar_url, status, status_text, metadata, created_at
            FROM principals
            WHERE workspace_id = $1
            ORDER BY created_at ASC
            "#,
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;
        let principals: Vec<Principal> = p_rows
            .iter()
            .map(row_to_principal)
            .collect::<ServerResult<Vec<_>>>()?;

        let channels = self.list_channels(workspace_id).await?;

        let m_rows = query(
            r#"
            SELECT id, workspace_id, channel_id, thread_root_id, author_id, seq,
                   client_nonce, blocks, reply_count, latest_reply_at, edited_at, created_at
            FROM messages
            WHERE workspace_id = $1 AND deleted_at IS NULL
            ORDER BY seq ASC
            LIMIT 1000
            "#,
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;
        let mut messages: Vec<Message> = m_rows
            .iter()
            .map(row_to_message)
            .collect::<ServerResult<Vec<_>>>()?;
        let ids: Vec<String> = messages.iter().map(|m| m.id.clone()).collect();
        let mut rx_map = load_reactions_for_messages(&self.pool, &ids).await?;
        for m in &mut messages {
            if let Some(rx) = rx_map.remove(&m.id) {
                m.reactions = rx;
            }
        }

        let ac_rows = query(
            r#"
            SELECT principal_id, workspace_id, owner_principal_id, execution_mode, harness, model, capabilities, endpoint_url, command
            FROM agent_configs
            WHERE workspace_id = $1
            "#,
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;
        let agent_configs: Vec<AgentConfig> = ac_rows
            .iter()
            .map(row_to_agent_config)
            .collect::<ServerResult<Vec<_>>>()?;

        let ui_profile = Some(self.get_ui_profile(workspace_id, principal_id).await?);
        let events = self.list_events_after(workspace_id, after_seq, limit).await?;
        let latest_seq = self.latest_seq(workspace_id).await?;

        Ok(SyncPullResponse {
            latest_seq,
            events,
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
        let rows = query(
            r#"
            SELECT seq, workspace_id, event, created_at
            FROM sync_events
            WHERE workspace_id = $1 AND seq > $2
            ORDER BY seq ASC
            LIMIT $3
            "#,
        )
        .bind(workspace_id)
        .bind(after_seq)
        .bind(i64::from(limit.clamp(1, 2000)))
        .fetch_all(&self.pool)
        .await?;

        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let ev_val: serde_json::Value = r.try_get("event")?;
            out.push(SyncEnvelope {
                seq: r.try_get("seq")?,
                workspace_id: r.try_get("workspace_id")?,
                timestamp: r.try_get("created_at")?,
                event: serde_json::from_value(ev_val)?,
            });
        }
        Ok(out)
    }

    async fn latest_seq(&self, workspace_id: &str) -> ServerResult<i64> {
        let seq: i64 = query_scalar(
            "SELECT COALESCE(MAX(seq), 0) FROM sync_events WHERE workspace_id = $1",
        )
        .bind(workspace_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(seq)
    }
}

fn row_to_workspace(row: &PgRow) -> ServerResult<Workspace> {
    Ok(Workspace {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        slug: row.try_get("slug")?,
        server_url: row.try_get("server_url")?,
        edit_history_visible: row.try_get("edit_history_visible")?,
        compliance_mode: row.try_get("compliance_mode")?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_principal(row: &PgRow) -> ServerResult<Principal> {
    let kind_str: String = row.try_get("kind")?;
    let status_str: String = row.try_get("status")?;
    Ok(Principal {
        id: row.try_get("id")?,
        workspace_id: row.try_get("workspace_id")?,
        kind: parse_principal_kind(&kind_str)?,
        handle: row.try_get("handle")?,
        display_name: row.try_get("display_name")?,
        avatar_url: row.try_get("avatar_url")?,
        status: parse_presence_status(&status_str),
        status_text: row.try_get("status_text")?,
        metadata: row.try_get("metadata")?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_channel(row: &PgRow) -> ServerResult<Channel> {
    Ok(Channel {
        id: row.try_get("id")?,
        workspace_id: row.try_get("workspace_id")?,
        parent_id: row.try_get("parent_id")?,
        path: row.try_get("path")?,
        slug: row.try_get("slug")?,
        name: row.try_get("name")?,
        topic: row.try_get("topic")?,
        is_private: row.try_get("is_private")?,
        inherit_parent_acl: row.try_get("inherit_parent_acl")?,
        is_dm: row.try_get("is_dm")?,
        unread_count: 0,
        mention_count: 0,
        archived_at: row.try_get("archived_at")?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_message(row: &PgRow) -> ServerResult<Message> {
    let blocks_val: serde_json::Value = row.try_get("blocks")?;
    let reply_count: i32 = row.try_get("reply_count")?;
    Ok(Message {
        id: row.try_get("id")?,
        workspace_id: row.try_get("workspace_id")?,
        channel_id: row.try_get("channel_id")?,
        thread_root_id: row.try_get("thread_root_id")?,
        author_id: row.try_get("author_id")?,
        seq: row.try_get("seq")?,
        client_nonce: row.try_get("client_nonce")?,
        blocks: serde_json::from_value(blocks_val)?,
        reactions: Vec::new(),
        reply_count: reply_count.max(0) as u32,
        latest_reply_at: row.try_get("latest_reply_at")?,
        edited_at: row.try_get("edited_at")?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_agent_config(row: &PgRow) -> ServerResult<AgentConfig> {
    let exec_str: String = row.try_get("execution_mode")?;
    let harness_str: String = row.try_get("harness")?;
    let caps_val: serde_json::Value = row.try_get("capabilities")?;
    Ok(AgentConfig {
        principal_id: row.try_get("principal_id")?,
        workspace_id: row.try_get("workspace_id")?,
        owner_principal_id: row.try_get("owner_principal_id")?,
        execution_mode: snake_to_enum(&exec_str)?,
        harness: snake_to_enum(&harness_str)?,
        model: row.try_get("model")?,
        capabilities: serde_json::from_value(caps_val)?,
        endpoint_url: row.try_get("endpoint_url")?,
        command: row.try_get("command")?,
    })
}

fn row_to_agent_run(row: &PgRow) -> ServerResult<AgentRun> {
    let exec_str: String = row.try_get("execution_mode")?;
    let harness_str: String = row.try_get("harness")?;
    let status_str: String = row.try_get("status")?;
    Ok(AgentRun {
        id: row.try_get("id")?,
        workspace_id: row.try_get("workspace_id")?,
        agent_id: row.try_get("agent_id")?,
        channel_id: row.try_get("channel_id")?,
        thread_root_id: row.try_get("thread_root_id")?,
        triggered_by: row.try_get("triggered_by")?,
        execution_mode: snake_to_enum(&exec_str)?,
        harness: snake_to_enum(&harness_str)?,
        status: snake_to_enum(&status_str)?,
        harness_session_ref: row.try_get("harness_session_ref")?,
        prompt: row.try_get("prompt")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn row_to_ui_profile(row: &PgRow) -> ServerResult<UiProfile> {
    let tokens_val: serde_json::Value = row.try_get("theme_tokens")?;
    let layout_val: Option<serde_json::Value> = row.try_get("layout_tree")?;
    let sidebar_width: i32 = row.try_get("sidebar_width")?;
    let thread_width: i32 = row.try_get("thread_width")?;
    let theme_tokens: BTreeMap<String, String> = serde_json::from_value(tokens_val)?;
    let layout_tree = layout_val.map(serde_json::from_value).transpose()?;
    Ok(UiProfile {
        principal_id: row.try_get("principal_id")?,
        workspace_id: row.try_get("workspace_id")?,
        theme_name: row.try_get("theme_name")?,
        theme_tokens,
        custom_css: row.try_get("custom_css")?,
        sidebar_width: sidebar_width.max(0) as u32,
        thread_width: thread_width.max(0) as u32,
        layout_tree,
        updated_at: row.try_get("updated_at")?,
    })
}

fn parse_principal_kind(raw: &str) -> ServerResult<PrincipalKind> {
    match raw {
        "human" => Ok(PrincipalKind::Human),
        "agent" => Ok(PrincipalKind::Agent),
        other => Err(ServerError::Internal(format!(
            "invalid principal kind '{other}'"
        ))),
    }
}

fn parse_presence_status(raw: &str) -> PresenceStatus {
    match raw {
        "online" => PresenceStatus::Online,
        "away" => PresenceStatus::Away,
        "busy" => PresenceStatus::Busy,
        _ => PresenceStatus::Offline,
    }
}

fn enum_to_snake<T: serde::Serialize>(val: &T) -> ServerResult<String> {
    let v = serde_json::to_value(val)?;
    v.as_str()
        .map(ToString::to_string)
        .ok_or_else(|| ServerError::Internal("expected string enum serialization".to_string()))
}

fn snake_to_enum<T: serde::de::DeserializeOwned>(raw: &str) -> ServerResult<T> {
    serde_json::from_value(serde_json::Value::String(raw.to_string())).map_err(ServerError::Json)
}
