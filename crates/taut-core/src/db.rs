use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use taut_protocol::{
    AgentConfig, AgentExecutionMode, AgentHarnessKind, AgentRun, AgentRunStatus, ApprovalStatus,
    AttachmentRecord, Channel, ChannelDeleteStrategy, ChannelId, Message, MessageBlock,
    MessageId, MessageRevision, PresenceStatus, Principal, PrincipalKind, ReactionSummary,
    SearchHit, UiProfile, UpdateUiProfileRequest, Workspace, build_channel_path,
    extract_blocks_plain_text, new_id, sanitize_ltree_label,
};

use crate::error::CoreError;
use crate::models::{SessionRecord, WorkspaceSnapshot};

pub fn init_schema(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;
        PRAGMA synchronous = NORMAL;
        PRAGMA busy_timeout = 5000;

        CREATE TABLE IF NOT EXISTS workspaces (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            slug TEXT NOT NULL,
            server_url TEXT NOT NULL,
            edit_history_visible INTEGER NOT NULL DEFAULT 1,
            compliance_mode INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS sessions (
            workspace_id TEXT PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE,
            token TEXT NOT NULL,
            server_url TEXT NOT NULL,
            principal_id TEXT NOT NULL,
            sync_cursor INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS principals (
            id TEXT NOT NULL,
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            kind TEXT NOT NULL,
            handle TEXT NOT NULL,
            display_name TEXT NOT NULL,
            avatar_url TEXT,
            status TEXT NOT NULL,
            status_text TEXT,
            metadata_json TEXT NOT NULL DEFAULT '{}',
            created_at TEXT NOT NULL,
            PRIMARY KEY (workspace_id, id)
        );

        CREATE TABLE IF NOT EXISTS agent_configs (
            principal_id TEXT NOT NULL,
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            owner_principal_id TEXT NOT NULL,
            execution_mode TEXT NOT NULL,
            harness TEXT NOT NULL,
            model TEXT,
            capabilities_json TEXT NOT NULL DEFAULT '[]',
            endpoint_url TEXT,
            command TEXT,
            PRIMARY KEY (workspace_id, principal_id)
        );

        CREATE TABLE IF NOT EXISTS channels (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            parent_id TEXT REFERENCES channels(id) ON DELETE SET NULL,
            path TEXT NOT NULL,
            slug TEXT NOT NULL,
            name TEXT NOT NULL,
            topic TEXT,
            is_private INTEGER NOT NULL DEFAULT 0,
            inherit_parent_acl INTEGER NOT NULL DEFAULT 1,
            is_dm INTEGER NOT NULL DEFAULT 0,
            unread_count INTEGER NOT NULL DEFAULT 0,
            mention_count INTEGER NOT NULL DEFAULT 0,
            archived_at TEXT,
            created_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_channels_workspace_path
            ON channels(workspace_id, path);
        CREATE INDEX IF NOT EXISTS idx_channels_parent
            ON channels(workspace_id, parent_id);

        CREATE TABLE IF NOT EXISTS messages (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
            thread_root_id TEXT,
            author_id TEXT NOT NULL,
            seq INTEGER NOT NULL,
            client_nonce TEXT,
            blocks_json TEXT NOT NULL,
            reply_count INTEGER NOT NULL DEFAULT 0,
            latest_reply_at TEXT,
            edited_at TEXT,
            deleted_at TEXT,
            created_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_messages_channel_thread_seq
            ON messages(workspace_id, channel_id, thread_root_id, seq);
        CREATE INDEX IF NOT EXISTS idx_messages_workspace_seq
            ON messages(workspace_id, seq);
        CREATE UNIQUE INDEX IF NOT EXISTS idx_messages_workspace_nonce
            ON messages(workspace_id, client_nonce)
            WHERE client_nonce IS NOT NULL;

        CREATE TABLE IF NOT EXISTS message_revisions (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
            blocks_json TEXT NOT NULL,
            edited_by TEXT NOT NULL,
            edited_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_revisions_message
            ON message_revisions(message_id, edited_at);

        CREATE TABLE IF NOT EXISTS reactions (
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
            emoji TEXT NOT NULL,
            principal_id TEXT NOT NULL,
            created_at TEXT NOT NULL,
            PRIMARY KEY (message_id, emoji, principal_id)
        );

        CREATE INDEX IF NOT EXISTS idx_reactions_message
            ON reactions(message_id);
        CREATE INDEX IF NOT EXISTS idx_reactions_workspace_message
            ON reactions(workspace_id, message_id);

        CREATE TABLE IF NOT EXISTS attachments (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
            uploaded_by TEXT NOT NULL,
            filename TEXT NOT NULL,
            mime_type TEXT NOT NULL,
            size_bytes INTEGER NOT NULL,
            storage_key TEXT NOT NULL,
            sha256 TEXT NOT NULL,
            url TEXT NOT NULL,
            local_path TEXT,
            created_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_attachments_workspace_channel
            ON attachments(workspace_id, channel_id);

        CREATE TABLE IF NOT EXISTS agent_runs (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            agent_id TEXT NOT NULL,
            channel_id TEXT NOT NULL,
            thread_root_id TEXT,
            triggered_by TEXT NOT NULL,
            execution_mode TEXT NOT NULL,
            harness TEXT NOT NULL,
            status TEXT NOT NULL,
            harness_session_ref TEXT,
            prompt TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_agent_runs_workspace
            ON agent_runs(workspace_id, created_at);

        CREATE TABLE IF NOT EXISTS ui_profiles (
            workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
            principal_id TEXT NOT NULL,
            theme_name TEXT NOT NULL,
            theme_tokens_json TEXT NOT NULL DEFAULT '{}',
            custom_css TEXT NOT NULL DEFAULT '',
            sidebar_width INTEGER NOT NULL DEFAULT 264,
            thread_width INTEGER NOT NULL DEFAULT 380,
            layout_tree_json TEXT,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (workspace_id, principal_id)
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
            message_id UNINDEXED,
            workspace_id UNINDEXED,
            channel_id UNINDEXED,
            content,
            tokenize='unicode61'
        );
        "#,
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Timestamp & enum helpers
// ---------------------------------------------------------------------------

fn fmt_dt(dt: &DateTime<Utc>) -> String {
    dt.to_rfc3339()
}

fn parse_dt(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn parse_opt_dt(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.as_deref().map(parse_dt)
}

fn enum_to_str<T: serde::Serialize>(val: &T) -> Result<String, CoreError> {
    let s = serde_json::to_string(val)?;
    Ok(s.trim_matches('"').to_string())
}

fn enum_from_str<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T, CoreError> {
    let quoted = serde_json::to_string(raw)?;
    Ok(serde_json::from_str(&quoted)?)
}

fn like_escape(prefix: &str) -> String {
    prefix
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

// ---------------------------------------------------------------------------
// Workspaces & Sessions
// ---------------------------------------------------------------------------

pub fn upsert_workspace(conn: &Connection, ws: &Workspace) -> Result<(), CoreError> {
    conn.execute(
        r#"
        INSERT INTO workspaces (
            id, name, slug, server_url, edit_history_visible, compliance_mode, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        ON CONFLICT(id) DO UPDATE SET
            name = excluded.name,
            slug = excluded.slug,
            server_url = excluded.server_url,
            edit_history_visible = excluded.edit_history_visible,
            compliance_mode = excluded.compliance_mode
        "#,
        params![
            ws.id,
            ws.name,
            ws.slug,
            ws.server_url,
            ws.edit_history_visible as i32,
            ws.compliance_mode as i32,
            fmt_dt(&ws.created_at),
        ],
    )?;
    Ok(())
}

pub fn get_workspace(conn: &Connection, workspace_id: &str) -> Result<Workspace, CoreError> {
    conn.query_row(
        r#"
        SELECT id, name, slug, server_url, edit_history_visible, compliance_mode, created_at
        FROM workspaces
        WHERE id = ?1
        "#,
        params![workspace_id],
        |row| {
            Ok(Workspace {
                id: row.get(0)?,
                name: row.get(1)?,
                slug: row.get(2)?,
                server_url: row.get(3)?,
                edit_history_visible: row.get::<_, i32>(4)? != 0,
                compliance_mode: row.get::<_, i32>(5)? != 0,
                created_at: parse_dt(&row.get::<_, String>(6)?),
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("workspace {workspace_id}")))
}

pub fn list_workspaces(conn: &Connection) -> Result<Vec<Workspace>, CoreError> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, name, slug, server_url, edit_history_visible, compliance_mode, created_at
        FROM workspaces
        ORDER BY created_at ASC, id ASC
        "#,
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(Workspace {
            id: row.get(0)?,
            name: row.get(1)?,
            slug: row.get(2)?,
            server_url: row.get(3)?,
            edit_history_visible: row.get::<_, i32>(4)? != 0,
            compliance_mode: row.get::<_, i32>(5)? != 0,
            created_at: parse_dt(&row.get::<_, String>(6)?),
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn upsert_session(conn: &Connection, session: &SessionRecord) -> Result<(), CoreError> {
    conn.execute(
        r#"
        INSERT INTO sessions (workspace_id, token, server_url, principal_id, sync_cursor, updated_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6)
        ON CONFLICT(workspace_id) DO UPDATE SET
            token = excluded.token,
            server_url = excluded.server_url,
            principal_id = excluded.principal_id,
            sync_cursor = MAX(sessions.sync_cursor, excluded.sync_cursor),
            updated_at = excluded.updated_at
        "#,
        params![
            session.workspace_id,
            session.token,
            session.server_url,
            session.principal_id,
            session.sync_cursor,
            fmt_dt(&session.updated_at),
        ],
    )?;
    Ok(())
}

pub fn get_session(conn: &Connection, workspace_id: &str) -> Result<Option<SessionRecord>, CoreError> {
    let rec = conn
        .query_row(
            r#"
            SELECT workspace_id, token, server_url, principal_id, sync_cursor, updated_at
            FROM sessions
            WHERE workspace_id = ?1
            "#,
            params![workspace_id],
            |row| {
                Ok(SessionRecord {
                    workspace_id: row.get(0)?,
                    token: row.get(1)?,
                    server_url: row.get(2)?,
                    principal_id: row.get(3)?,
                    sync_cursor: row.get(4)?,
                    updated_at: parse_dt(&row.get::<_, String>(5)?),
                })
            },
        )
        .optional()?;
    Ok(rec)
}

pub fn advance_sync_cursor(
    conn: &Connection,
    workspace_id: &str,
    seq: i64,
) -> Result<(), CoreError> {
    conn.execute(
        r#"
        UPDATE sessions
        SET sync_cursor = MAX(sync_cursor, ?2), updated_at = ?3
        WHERE workspace_id = ?1
        "#,
        params![workspace_id, seq, fmt_dt(&Utc::now())],
    )?;
    Ok(())
}

pub fn resolve_current_principal_id(
    conn: &Connection,
    workspace_id: &str,
) -> Result<String, CoreError> {
    if let Some(session) = get_session(conn, workspace_id)? {
        return Ok(session.principal_id);
    }
    let pid: Option<String> = conn
        .query_row(
            r#"
            SELECT id FROM principals
            WHERE workspace_id = ?1
            ORDER BY CASE WHEN kind = 'human' THEN 0 ELSE 1 END, created_at ASC, id ASC
            LIMIT 1
            "#,
            params![workspace_id],
            |row| row.get(0),
        )
        .optional()?;
    pid.ok_or_else(|| CoreError::NotFound(format!("no principal in workspace {workspace_id}")))
}

// ---------------------------------------------------------------------------
// Principals & Agent Configs
// ---------------------------------------------------------------------------

pub fn upsert_principal(conn: &Connection, p: &Principal) -> Result<(), CoreError> {
    let kind = enum_to_str(&p.kind)?;
    let status = enum_to_str(&p.status)?;
    let metadata_json = serde_json::to_string(&p.metadata)?;
    conn.execute(
        r#"
        INSERT INTO principals (
            id, workspace_id, kind, handle, display_name, avatar_url,
            status, status_text, metadata_json, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
        ON CONFLICT(workspace_id, id) DO UPDATE SET
            kind = excluded.kind,
            handle = excluded.handle,
            display_name = excluded.display_name,
            avatar_url = excluded.avatar_url,
            status = excluded.status,
            status_text = excluded.status_text,
            metadata_json = excluded.metadata_json
        "#,
        params![
            p.id,
            p.workspace_id,
            kind,
            p.handle,
            p.display_name,
            p.avatar_url,
            status,
            p.status_text,
            metadata_json,
            fmt_dt(&p.created_at),
        ],
    )?;
    Ok(())
}

pub fn list_principals(conn: &Connection, workspace_id: &str) -> Result<Vec<Principal>, CoreError> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, workspace_id, kind, handle, display_name, avatar_url,
               status, status_text, metadata_json, created_at
        FROM principals
        WHERE workspace_id = ?1
        ORDER BY CASE WHEN kind = 'human' THEN 0 ELSE 1 END, created_at ASC, id ASC
        "#,
    )?;
    let rows = stmt.query_map(params![workspace_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, Option<String>>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, Option<String>>(7)?,
            row.get::<_, String>(8)?,
            row.get::<_, String>(9)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (id, ws_id, kind, handle, display_name, avatar_url, status, status_text, meta, created) =
            r?;
        out.push(Principal {
            id,
            workspace_id: ws_id,
            kind: enum_from_str::<PrincipalKind>(&kind)?,
            handle,
            display_name,
            avatar_url,
            status: enum_from_str::<PresenceStatus>(&status)?,
            status_text,
            metadata: serde_json::from_str(&meta).unwrap_or(serde_json::Value::Null),
            created_at: parse_dt(&created),
        });
    }
    Ok(out)
}

pub fn upsert_agent_config(conn: &Connection, cfg: &AgentConfig) -> Result<(), CoreError> {
    let execution_mode = enum_to_str(&cfg.execution_mode)?;
    let harness = enum_to_str(&cfg.harness)?;
    let capabilities_json = serde_json::to_string(&cfg.capabilities)?;
    conn.execute(
        r#"
        INSERT INTO agent_configs (
            principal_id, workspace_id, owner_principal_id, execution_mode,
            harness, model, capabilities_json, endpoint_url, command
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        ON CONFLICT(workspace_id, principal_id) DO UPDATE SET
            owner_principal_id = excluded.owner_principal_id,
            execution_mode = excluded.execution_mode,
            harness = excluded.harness,
            model = excluded.model,
            capabilities_json = excluded.capabilities_json,
            endpoint_url = excluded.endpoint_url,
            command = excluded.command
        "#,
        params![
            cfg.principal_id,
            cfg.workspace_id,
            cfg.owner_principal_id,
            execution_mode,
            harness,
            cfg.model,
            capabilities_json,
            cfg.endpoint_url,
            cfg.command,
        ],
    )?;
    Ok(())
}

pub fn list_agent_configs(
    conn: &Connection,
    workspace_id: &str,
) -> Result<Vec<AgentConfig>, CoreError> {
    let mut stmt = conn.prepare(
        r#"
        SELECT principal_id, workspace_id, owner_principal_id, execution_mode,
               harness, model, capabilities_json, endpoint_url, command
        FROM agent_configs
        WHERE workspace_id = ?1
        ORDER BY principal_id ASC
        "#,
    )?;
    let rows = stmt.query_map(params![workspace_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, Option<String>>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, Option<String>>(7)?,
            row.get::<_, Option<String>>(8)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (pid, ws_id, owner, mode, harness, model, caps, endpoint, cmd) = r?;
        out.push(AgentConfig {
            principal_id: pid,
            workspace_id: ws_id,
            owner_principal_id: owner,
            execution_mode: enum_from_str::<AgentExecutionMode>(&mode)?,
            harness: enum_from_str::<AgentHarnessKind>(&harness)?,
            model,
            capabilities: serde_json::from_str(&caps).unwrap_or_default(),
            endpoint_url: endpoint,
            command: cmd,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Channels (Nested ltree hierarchy)
// ---------------------------------------------------------------------------

fn channel_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Channel> {
    Ok(Channel {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        parent_id: row.get(2)?,
        path: row.get(3)?,
        slug: row.get(4)?,
        name: row.get(5)?,
        topic: row.get(6)?,
        is_private: row.get::<_, i32>(7)? != 0,
        inherit_parent_acl: row.get::<_, i32>(8)? != 0,
        is_dm: row.get::<_, i32>(9)? != 0,
        unread_count: row.get::<_, u32>(10)?,
        mention_count: row.get::<_, u32>(11)?,
        archived_at: parse_opt_dt(row.get(12)?),
        created_at: parse_dt(&row.get::<_, String>(13)?),
    })
}

pub fn upsert_channel(conn: &Connection, ch: &Channel) -> Result<(), CoreError> {
    conn.execute(
        r#"
        INSERT INTO channels (
            id, workspace_id, parent_id, path, slug, name, topic,
            is_private, inherit_parent_acl, is_dm, unread_count, mention_count,
            archived_at, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
        ON CONFLICT(id) DO UPDATE SET
            parent_id = excluded.parent_id,
            path = excluded.path,
            slug = excluded.slug,
            name = excluded.name,
            topic = excluded.topic,
            is_private = excluded.is_private,
            inherit_parent_acl = excluded.inherit_parent_acl,
            is_dm = excluded.is_dm,
            unread_count = excluded.unread_count,
            mention_count = excluded.mention_count,
            archived_at = excluded.archived_at
        "#,
        params![
            ch.id,
            ch.workspace_id,
            ch.parent_id,
            ch.path,
            ch.slug,
            ch.name,
            ch.topic,
            ch.is_private as i32,
            ch.inherit_parent_acl as i32,
            ch.is_dm as i32,
            ch.unread_count,
            ch.mention_count,
            ch.archived_at.as_ref().map(fmt_dt),
            fmt_dt(&ch.created_at),
        ],
    )?;
    Ok(())
}

pub fn get_channel(
    conn: &Connection,
    workspace_id: &str,
    channel_id: &str,
) -> Result<Channel, CoreError> {
    conn.query_row(
        r#"
        SELECT id, workspace_id, parent_id, path, slug, name, topic,
               is_private, inherit_parent_acl, is_dm, unread_count, mention_count,
               archived_at, created_at
        FROM channels
        WHERE workspace_id = ?1 AND id = ?2
        "#,
        params![workspace_id, channel_id],
        channel_from_row,
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("channel {channel_id} in workspace {workspace_id}")))
}

pub fn list_channels(conn: &Connection, workspace_id: &str) -> Result<Vec<Channel>, CoreError> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, workspace_id, parent_id, path, slug, name, topic,
               is_private, inherit_parent_acl, is_dm, unread_count, mention_count,
               archived_at, created_at
        FROM channels
        WHERE workspace_id = ?1
        ORDER BY is_dm ASC, path ASC, created_at ASC
        "#,
    )?;
    let rows = stmt.query_map(params![workspace_id], channel_from_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn create_channel_local(
    conn: &Connection,
    workspace_id: &str,
    parent_id: Option<&str>,
    name: &str,
    slug: Option<&str>,
    topic: Option<String>,
    is_private: bool,
    inherit_parent_acl: bool,
    is_dm: bool,
) -> Result<Channel, CoreError> {
    if name.trim().is_empty() {
        return Err(CoreError::Validation("channel name cannot be empty".into()));
    }
    // Verify workspace exists.
    let _ = get_workspace(conn, workspace_id)?;

    let parent = match parent_id {
        Some(pid) => Some(get_channel(conn, workspace_id, pid)?),
        None => None,
    };

    let clean_slug = sanitize_ltree_label(slug.unwrap_or(name));
    let path = build_channel_path(parent.as_ref().map(|p| p.path.as_str()), &clean_slug);
    let ch = Channel {
        id: new_id(),
        workspace_id: workspace_id.to_string(),
        parent_id: parent.map(|p| p.id),
        path,
        slug: clean_slug,
        name: name.trim().to_string(),
        topic,
        is_private,
        inherit_parent_acl,
        is_dm,
        unread_count: 0,
        mention_count: 0,
        archived_at: None,
        created_at: Utc::now(),
    };
    upsert_channel(conn, &ch)?;
    Ok(ch)
}

pub fn move_channel_local(
    conn: &mut Connection,
    workspace_id: &str,
    channel_id: &str,
    new_parent_id: Option<&str>,
) -> Result<(Channel, Vec<Channel>), CoreError> {
    let tx = conn.transaction()?;
    let target = get_channel(&tx, workspace_id, channel_id)?;

    let new_parent = match new_parent_id {
        Some(pid) => {
            if pid == channel_id {
                return Err(CoreError::Validation(
                    "cannot move a channel under itself".into(),
                ));
            }
            let p = get_channel(&tx, workspace_id, pid)?;
            let descendant_prefix = format!("{}.", target.path);
            if p.path == target.path || p.path.starts_with(&descendant_prefix) {
                return Err(CoreError::Validation(
                    "cannot move a channel under one of its descendants".into(),
                ));
            }
            Some(p)
        }
        None => None,
    };

    let old_path = target.path.clone();
    let new_path = build_channel_path(new_parent.as_ref().map(|p| p.path.as_str()), &target.slug);

    tx.execute(
        r#"
        UPDATE channels
        SET parent_id = ?3, path = ?4
        WHERE workspace_id = ?1 AND id = ?2
        "#,
        params![workspace_id, channel_id, new_parent_id, new_path],
    )?;

    // Rewrite all descendant paths.
    let like_pattern = format!("{}.%", like_escape(&old_path));
    let descendants: Vec<(String, String)> = {
        let mut stmt = tx.prepare(
            r#"
            SELECT id, path FROM channels
            WHERE workspace_id = ?1 AND path LIKE ?2 ESCAPE '\'
            "#,
        )?;
        let rows = stmt.query_map(params![workspace_id, like_pattern], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        list
    };

    let mut updated_descendants = Vec::with_capacity(descendants.len());
    for (desc_id, desc_path) in descendants {
        let suffix = &desc_path[old_path.len()..];
        let rewritten = format!("{new_path}{suffix}");
        tx.execute(
            "UPDATE channels SET path = ?3 WHERE workspace_id = ?1 AND id = ?2",
            params![workspace_id, desc_id, rewritten],
        )?;
        updated_descendants.push(get_channel(&tx, workspace_id, &desc_id)?);
    }

    let updated = get_channel(&tx, workspace_id, channel_id)?;
    tx.commit()?;
    Ok((updated, updated_descendants))
}

pub fn delete_channel_local(
    conn: &mut Connection,
    workspace_id: &str,
    channel_id: &str,
    strategy: ChannelDeleteStrategy,
) -> Result<(Vec<ChannelId>, Vec<Channel>), CoreError> {
    let tx = conn.transaction()?;
    let target = get_channel(&tx, workspace_id, channel_id)?;
    let old_path = target.path.clone();
    let like_pattern = format!("{}.%", like_escape(&old_path));

    let descendants: Vec<(String, String, Option<String>)> = {
        let mut stmt = tx.prepare(
            r#"
            SELECT id, path, parent_id FROM channels
            WHERE workspace_id = ?1 AND path LIKE ?2 ESCAPE '\'
            "#,
        )?;
        let rows = stmt.query_map(params![workspace_id, like_pattern], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        list
    };

    match strategy {
        ChannelDeleteStrategy::Cascade => {
            let mut deleted_ids = Vec::with_capacity(1 + descendants.len());
            deleted_ids.push(channel_id.to_string());
            for (desc_id, _, _) in &descendants {
                deleted_ids.push(desc_id.clone());
            }

            // Purge FTS5 rows for every deleted channel before deleting channels (which cascade-deletes messages).
            for cid in &deleted_ids {
                tx.execute(
                    "DELETE FROM messages_fts WHERE workspace_id = ?1 AND channel_id = ?2",
                    params![workspace_id, cid],
                )?;
            }

            tx.execute(
                r#"
                DELETE FROM channels
                WHERE workspace_id = ?1 AND (id = ?2 OR path LIKE ?3 ESCAPE '\')
                "#,
                params![workspace_id, channel_id, like_pattern],
            )?;

            tx.commit()?;
            Ok((deleted_ids, Vec::new()))
        }
        ChannelDeleteStrategy::ReparentToParent => {
            let grandparent_path: Option<String> = match target.parent_id.as_deref() {
                Some(pid) => Some(get_channel(&tx, workspace_id, pid)?.path),
                None => None,
            };

            // Reparent direct children to target.parent_id.
            tx.execute(
                r#"
                UPDATE channels
                SET parent_id = ?3
                WHERE workspace_id = ?1 AND parent_id = ?2
                "#,
                params![workspace_id, channel_id, target.parent_id],
            )?;

            // Rewrite paths for all descendants by stripping `old_path.` and prepending `grandparent_path`.
            let prefix_len = old_path.len() + 1;
            let mut reparented_ids = Vec::with_capacity(descendants.len());
            let mut reparented_channels = Vec::with_capacity(descendants.len());
            for (desc_id, desc_path, _) in descendants {
                let suffix = if desc_path.len() > prefix_len {
                    &desc_path[prefix_len..]
                } else {
                    desc_path.as_str()
                };
                let rewritten = match grandparent_path.as_deref() {
                    Some(gp) if !gp.is_empty() => format!("{gp}.{suffix}"),
                    _ => suffix.to_string(),
                };
                tx.execute(
                    "UPDATE channels SET path = ?3 WHERE workspace_id = ?1 AND id = ?2",
                    params![workspace_id, desc_id, rewritten],
                )?;
                reparented_ids.push(desc_id.clone());
                reparented_channels.push(get_channel(&tx, workspace_id, &desc_id)?);
            }

            // Purge FTS5 rows only for the deleted channel itself.
            tx.execute(
                "DELETE FROM messages_fts WHERE workspace_id = ?1 AND channel_id = ?2",
                params![workspace_id, channel_id],
            )?;
            tx.execute(
                "DELETE FROM channels WHERE workspace_id = ?1 AND id = ?2",
                params![workspace_id, channel_id],
            )?;

            tx.commit()?;
            Ok((reparented_ids, reparented_channels))
        }
    }
}

// ---------------------------------------------------------------------------
// Messages, FTS5, Revisions, Reactions
// ---------------------------------------------------------------------------

fn fts_upsert(
    tx: &Transaction<'_>,
    message_id: &str,
    workspace_id: &str,
    channel_id: &str,
    blocks: &[MessageBlock],
) -> Result<(), CoreError> {
    let plain = extract_blocks_plain_text(blocks);
    tx.execute(
        "DELETE FROM messages_fts WHERE message_id = ?1",
        params![message_id],
    )?;
    tx.execute(
        r#"
        INSERT INTO messages_fts (message_id, workspace_id, channel_id, content)
        VALUES (?1, ?2, ?3, ?4)
        "#,
        params![message_id, workspace_id, channel_id, plain],
    )?;
    Ok(())
}

pub fn next_workspace_seq(conn: &Connection, workspace_id: &str) -> Result<i64, CoreError> {
    let max_msg: i64 = conn.query_row(
        "SELECT COALESCE(MAX(seq), 0) FROM messages WHERE workspace_id = ?1",
        params![workspace_id],
        |row| row.get(0),
    )?;
    let max_cursor: i64 = conn
        .query_row(
            "SELECT COALESCE(sync_cursor, 0) FROM sessions WHERE workspace_id = ?1",
            params![workspace_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0);
    Ok(max_msg.max(max_cursor) + 1)
}

fn load_reactions_for_message(
    conn: &Connection,
    message_id: &str,
) -> Result<Vec<ReactionSummary>, CoreError> {
    let mut stmt = conn.prepare(
        r#"
        SELECT emoji, principal_id
        FROM reactions
        WHERE message_id = ?1
        ORDER BY emoji ASC, created_at ASC, principal_id ASC
        "#,
    )?;
    let rows = stmt.query_map(params![message_id], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in rows {
        let (emoji, pid) = r?;
        grouped.entry(emoji).or_default().push(pid);
    }
    Ok(grouped
        .into_iter()
        .map(|(emoji, principal_ids)| ReactionSummary {
            emoji,
            count: principal_ids.len() as u32,
            principal_ids,
        })
        .collect())
}

fn load_reactions_for_channel(
    conn: &Connection,
    workspace_id: &str,
    channel_id: &str,
) -> Result<HashMap<String, Vec<ReactionSummary>>, CoreError> {
    let mut stmt = conn.prepare(
        r#"
        SELECT r.message_id, r.emoji, r.principal_id
        FROM reactions r
        INNER JOIN messages m ON m.id = r.message_id
        WHERE r.workspace_id = ?1 AND m.channel_id = ?2
        ORDER BY r.message_id ASC, r.emoji ASC, r.created_at ASC, r.principal_id ASC
        "#,
    )?;
    let rows = stmt.query_map(params![workspace_id, channel_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut per_msg: HashMap<String, BTreeMap<String, Vec<String>>> = HashMap::new();
    for r in rows {
        let (mid, emoji, pid) = r?;
        per_msg
            .entry(mid)
            .or_default()
            .entry(emoji)
            .or_default()
            .push(pid);
    }
    Ok(per_msg
        .into_iter()
        .map(|(mid, by_emoji)| {
            let list = by_emoji
                .into_iter()
                .map(|(emoji, principal_ids)| ReactionSummary {
                    emoji,
                    count: principal_ids.len() as u32,
                    principal_ids,
                })
                .collect();
            (mid, list)
        })
        .collect())
}

fn replace_message_reactions_tx(
    tx: &Transaction<'_>,
    workspace_id: &str,
    message_id: &str,
    reactions: &[ReactionSummary],
) -> Result<(), CoreError> {
    tx.execute(
        "DELETE FROM reactions WHERE message_id = ?1",
        params![message_id],
    )?;
    let now = fmt_dt(&Utc::now());
    for summary in reactions {
        for pid in &summary.principal_ids {
            tx.execute(
                r#"
                INSERT OR IGNORE INTO reactions (workspace_id, message_id, emoji, principal_id, created_at)
                VALUES (?1, ?2, ?3, ?4, ?5)
                "#,
                params![workspace_id, message_id, summary.emoji, pid, now],
            )?;
        }
    }
    Ok(())
}

pub fn get_message(
    conn: &Connection,
    workspace_id: &str,
    message_id: &str,
) -> Result<Option<Message>, CoreError> {
    let row_opt = conn
        .query_row(
            r#"
            SELECT id, workspace_id, channel_id, thread_root_id, author_id, seq,
                   client_nonce, blocks_json, reply_count, latest_reply_at, edited_at, created_at
            FROM messages
            WHERE workspace_id = ?1 AND id = ?2 AND deleted_at IS NULL
            "#,
            params![workspace_id, message_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, u32>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                    row.get::<_, String>(11)?,
                ))
            },
        )
        .optional()?;

    match row_opt {
        None => Ok(None),
        Some((
            id,
            ws_id,
            channel_id,
            thread_root_id,
            author_id,
            seq,
            client_nonce,
            blocks_json,
            reply_count,
            latest_reply_at,
            edited_at,
            created_at,
        )) => {
            let reactions = load_reactions_for_message(conn, &id)?;
            Ok(Some(Message {
                id,
                workspace_id: ws_id,
                channel_id,
                thread_root_id,
                author_id,
                seq,
                client_nonce,
                blocks: serde_json::from_str(&blocks_json)?,
                reactions,
                reply_count,
                latest_reply_at: parse_opt_dt(latest_reply_at),
                edited_at: parse_opt_dt(edited_at),
                created_at: parse_dt(&created_at),
            }))
        }
    }
}

pub fn find_message_by_nonce(
    conn: &Connection,
    workspace_id: &str,
    client_nonce: &str,
) -> Result<Option<Message>, CoreError> {
    let id_opt: Option<String> = conn
        .query_row(
            r#"
            SELECT id FROM messages
            WHERE workspace_id = ?1 AND client_nonce = ?2 AND deleted_at IS NULL
            "#,
            params![workspace_id, client_nonce],
            |row| row.get(0),
        )
        .optional()?;
    match id_opt {
        Some(id) => get_message(conn, workspace_id, &id),
        None => Ok(None),
    }
}

pub fn list_messages(
    conn: &Connection,
    workspace_id: &str,
    channel_id: &str,
    thread_root_id: Option<&str>,
) -> Result<Vec<Message>, CoreError> {
    let mut reactions_map = load_reactions_for_channel(conn, workspace_id, channel_id)?;
    let mut out = Vec::new();

    if let Some(root_id) = thread_root_id {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, workspace_id, channel_id, thread_root_id, author_id, seq,
                   client_nonce, blocks_json, reply_count, latest_reply_at, edited_at, created_at
            FROM messages
            WHERE workspace_id = ?1 AND channel_id = ?2 AND thread_root_id = ?3 AND deleted_at IS NULL
            ORDER BY seq ASC, created_at ASC
            "#,
        )?;
        let rows = stmt.query_map(params![workspace_id, channel_id, root_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, u32>(8)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<String>>(10)?,
                row.get::<_, String>(11)?,
            ))
        })?;
        for r in rows {
            let (
                id,
                ws_id,
                ch_id,
                tr_id,
                author_id,
                seq,
                client_nonce,
                blocks_json,
                reply_count,
                latest_reply_at,
                edited_at,
                created_at,
            ) = r?;
            let reactions = reactions_map.remove(&id).unwrap_or_default();
            out.push(Message {
                id,
                workspace_id: ws_id,
                channel_id: ch_id,
                thread_root_id: tr_id,
                author_id,
                seq,
                client_nonce,
                blocks: serde_json::from_str(&blocks_json)?,
                reactions,
                reply_count,
                latest_reply_at: parse_opt_dt(latest_reply_at),
                edited_at: parse_opt_dt(edited_at),
                created_at: parse_dt(&created_at),
            });
        }
    } else {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, workspace_id, channel_id, thread_root_id, author_id, seq,
                   client_nonce, blocks_json, reply_count, latest_reply_at, edited_at, created_at
            FROM messages
            WHERE workspace_id = ?1 AND channel_id = ?2 AND thread_root_id IS NULL AND deleted_at IS NULL
            ORDER BY seq ASC, created_at ASC
            "#,
        )?;
        let rows = stmt.query_map(params![workspace_id, channel_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, u32>(8)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<String>>(10)?,
                row.get::<_, String>(11)?,
            ))
        })?;
        for r in rows {
            let (
                id,
                ws_id,
                ch_id,
                tr_id,
                author_id,
                seq,
                client_nonce,
                blocks_json,
                reply_count,
                latest_reply_at,
                edited_at,
                created_at,
            ) = r?;
            let reactions = reactions_map.remove(&id).unwrap_or_default();
            out.push(Message {
                id,
                workspace_id: ws_id,
                channel_id: ch_id,
                thread_root_id: tr_id,
                author_id,
                seq,
                client_nonce,
                blocks: serde_json::from_str(&blocks_json)?,
                reactions,
                reply_count,
                latest_reply_at: parse_opt_dt(latest_reply_at),
                edited_at: parse_opt_dt(edited_at),
                created_at: parse_dt(&created_at),
            });
        }
    }

    Ok(out)
}

/// Inserts or updates a message (reconciling any optimistic message with matching `client_nonce`).
/// Returns `(message, was_newly_inserted)`.
pub fn upsert_message_with_dedup(
    conn: &mut Connection,
    msg: &Message,
    increment_parent_on_insert: bool,
) -> Result<(Message, bool), CoreError> {
    let tx = conn.transaction()?;

    // Check if an optimistic local message exists with the same client_nonce but different ID.
    let existing_by_nonce: Option<String> = match msg.client_nonce.as_deref() {
        Some(nonce) => tx
            .query_row(
                "SELECT id FROM messages WHERE workspace_id = ?1 AND client_nonce = ?2",
                params![msg.workspace_id, nonce],
                |row| row.get(0),
            )
            .optional()?,
        None => None,
    };

    if let Some(old_id) = existing_by_nonce {
        if old_id != msg.id {
            // Reconcile optimistic message ID to authoritative remote ID without double-counting replies.
            tx.execute(
                "UPDATE messages SET client_nonce = NULL WHERE id = ?1",
                params![old_id],
            )?;
            let blocks_json = serde_json::to_string(&msg.blocks)?;
            tx.execute(
                r#"
                INSERT INTO messages (
                    id, workspace_id, channel_id, thread_root_id, author_id, seq,
                    client_nonce, blocks_json, reply_count, latest_reply_at, edited_at, deleted_at, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL, ?12)
                ON CONFLICT(id) DO UPDATE SET
                    seq = excluded.seq,
                    blocks_json = excluded.blocks_json,
                    reply_count = MAX(messages.reply_count, excluded.reply_count),
                    latest_reply_at = COALESCE(excluded.latest_reply_at, messages.latest_reply_at),
                    edited_at = excluded.edited_at,
                    deleted_at = NULL
                "#,
                params![
                    msg.id,
                    msg.workspace_id,
                    msg.channel_id,
                    msg.thread_root_id,
                    msg.author_id,
                    msg.seq,
                    msg.client_nonce,
                    blocks_json,
                    msg.reply_count,
                    msg.latest_reply_at.as_ref().map(fmt_dt),
                    msg.edited_at.as_ref().map(fmt_dt),
                    fmt_dt(&msg.created_at),
                ],
            )?;
            tx.execute(
                "UPDATE messages SET thread_root_id = ?2 WHERE workspace_id = ?3 AND thread_root_id = ?1",
                params![old_id, msg.id, msg.workspace_id],
            )?;
            tx.execute(
                "UPDATE OR IGNORE reactions SET message_id = ?2 WHERE message_id = ?1",
                params![old_id, msg.id],
            )?;
            tx.execute(
                "DELETE FROM messages_fts WHERE message_id = ?1",
                params![old_id],
            )?;
            tx.execute("DELETE FROM messages WHERE id = ?1", params![old_id])?;
            fts_upsert(&tx, &msg.id, &msg.workspace_id, &msg.channel_id, &msg.blocks)?;
            if !msg.reactions.is_empty() {
                replace_message_reactions_tx(&tx, &msg.workspace_id, &msg.id, &msg.reactions)?;
            }
            tx.commit()?;
            let stored = get_message(conn, &msg.workspace_id, &msg.id)?
                .unwrap_or_else(|| msg.clone());
            return Ok((stored, false));
        }
    }

    let existed: bool = tx
        .query_row(
            "SELECT 1 FROM messages WHERE id = ?1",
            params![msg.id],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);

    let blocks_json = serde_json::to_string(&msg.blocks)?;
    tx.execute(
        r#"
        INSERT INTO messages (
            id, workspace_id, channel_id, thread_root_id, author_id, seq,
            client_nonce, blocks_json, reply_count, latest_reply_at, edited_at, deleted_at, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL, ?12)
        ON CONFLICT(id) DO UPDATE SET
            seq = excluded.seq,
            blocks_json = excluded.blocks_json,
            reply_count = MAX(messages.reply_count, excluded.reply_count),
            latest_reply_at = COALESCE(excluded.latest_reply_at, messages.latest_reply_at),
            edited_at = excluded.edited_at,
            deleted_at = NULL
        "#,
        params![
            msg.id,
            msg.workspace_id,
            msg.channel_id,
            msg.thread_root_id,
            msg.author_id,
            msg.seq,
            msg.client_nonce,
            blocks_json,
            msg.reply_count,
            msg.latest_reply_at.as_ref().map(fmt_dt),
            msg.edited_at.as_ref().map(fmt_dt),
            fmt_dt(&msg.created_at),
        ],
    )?;

    fts_upsert(&tx, &msg.id, &msg.workspace_id, &msg.channel_id, &msg.blocks)?;

    if !msg.reactions.is_empty() {
        replace_message_reactions_tx(&tx, &msg.workspace_id, &msg.id, &msg.reactions)?;
    }

    if !existed && increment_parent_on_insert {
        if let Some(ref root_id) = msg.thread_root_id {
            tx.execute(
                r#"
                UPDATE messages
                SET reply_count = reply_count + 1, latest_reply_at = ?3
                WHERE workspace_id = ?1 AND id = ?2
                "#,
                params![msg.workspace_id, root_id, fmt_dt(&msg.created_at)],
            )?;
        }
    }

    tx.commit()?;
    let stored = get_message(conn, &msg.workspace_id, &msg.id)?.unwrap_or_else(|| msg.clone());
    Ok((stored, !existed))
}

pub fn edit_message_local(
    conn: &mut Connection,
    workspace_id: &str,
    message_id: &str,
    new_blocks: Vec<MessageBlock>,
) -> Result<Message, CoreError> {
    let tx = conn.transaction()?;
    let ws = get_workspace(&tx, workspace_id)?;
    let existing = get_message(&tx, workspace_id, message_id)?
        .ok_or_else(|| CoreError::NotFound(format!("message {message_id}")))?;
    let editor_id = resolve_current_principal_id(&tx, workspace_id)?;
    let now = Utc::now();

    if ws.edit_history_visible {
        let prev_blocks_json = serde_json::to_string(&existing.blocks)?;
        tx.execute(
            r#"
            INSERT INTO message_revisions (id, workspace_id, message_id, blocks_json, edited_by, edited_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            "#,
            params![
                new_id(),
                workspace_id,
                message_id,
                prev_blocks_json,
                editor_id,
                fmt_dt(&now),
            ],
        )?;
    }

    let new_blocks_json = serde_json::to_string(&new_blocks)?;
    tx.execute(
        r#"
        UPDATE messages
        SET blocks_json = ?3, edited_at = ?4
        WHERE workspace_id = ?1 AND id = ?2
        "#,
        params![workspace_id, message_id, new_blocks_json, fmt_dt(&now)],
    )?;

    fts_upsert(&tx, message_id, workspace_id, &existing.channel_id, &new_blocks)?;
    tx.commit()?;

    get_message(conn, workspace_id, message_id)?
        .ok_or_else(|| CoreError::NotFound(format!("message {message_id}")))
}

pub fn list_message_revisions(
    conn: &Connection,
    workspace_id: &str,
    message_id: &str,
) -> Result<Vec<MessageRevision>, CoreError> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, message_id, blocks_json, edited_by, edited_at
        FROM message_revisions
        WHERE workspace_id = ?1 AND message_id = ?2
        ORDER BY edited_at ASC, rowid ASC
        "#,
    )?;
    let rows = stmt.query_map(params![workspace_id, message_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (id, msg_id, blocks_json, edited_by, edited_at) = r?;
        out.push(MessageRevision {
            id,
            message_id: msg_id,
            blocks: serde_json::from_str(&blocks_json)?,
            edited_by,
            edited_at: parse_dt(&edited_at),
        });
    }
    Ok(out)
}

pub struct DeleteMessageOutcome {
    pub channel_id: ChannelId,
    pub thread_root_id: Option<MessageId>,
    pub purged: bool,
}

pub fn delete_message_local(
    conn: &mut Connection,
    workspace_id: &str,
    message_id: &str,
    force_purge: Option<bool>,
) -> Result<DeleteMessageOutcome, CoreError> {
    let tx = conn.transaction()?;
    let ws = get_workspace(&tx, workspace_id)?;

    let row_opt: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT channel_id, thread_root_id FROM messages WHERE workspace_id = ?1 AND id = ?2",
            params![workspace_id, message_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    let (channel_id, thread_root_id) =
        row_opt.ok_or_else(|| CoreError::NotFound(format!("message {message_id}")))?;

    let purge = force_purge.unwrap_or(!ws.compliance_mode);

    if purge {
        tx.execute(
            "DELETE FROM messages_fts WHERE message_id = ?1",
            params![message_id],
        )?;
        tx.execute(
            "DELETE FROM message_revisions WHERE message_id = ?1",
            params![message_id],
        )?;
        tx.execute(
            "DELETE FROM reactions WHERE message_id = ?1",
            params![message_id],
        )?;
        tx.execute(
            "DELETE FROM messages WHERE workspace_id = ?1 AND id = ?2",
            params![workspace_id, message_id],
        )?;
    } else {
        tx.execute(
            "UPDATE messages SET deleted_at = ?3 WHERE workspace_id = ?1 AND id = ?2",
            params![workspace_id, message_id, fmt_dt(&Utc::now())],
        )?;
    }

    if let Some(ref root_id) = thread_root_id {
        tx.execute(
            r#"
            UPDATE messages
            SET reply_count = MAX(0, reply_count - 1)
            WHERE workspace_id = ?1 AND id = ?2
            "#,
            params![workspace_id, root_id],
        )?;
    }

    tx.commit()?;
    Ok(DeleteMessageOutcome {
        channel_id,
        thread_root_id,
        purged: purge,
    })
}

pub fn toggle_reaction_local(
    conn: &mut Connection,
    workspace_id: &str,
    message_id: &str,
    emoji: &str,
) -> Result<Message, CoreError> {
    if emoji.trim().is_empty() {
        return Err(CoreError::Validation("reaction emoji cannot be empty".into()));
    }
    let tx = conn.transaction()?;
    let _ = get_message(&tx, workspace_id, message_id)?
        .ok_or_else(|| CoreError::NotFound(format!("message {message_id}")))?;
    let principal_id = resolve_current_principal_id(&tx, workspace_id)?;

    let exists: bool = tx
        .query_row(
            r#"
            SELECT 1 FROM reactions
            WHERE message_id = ?1 AND emoji = ?2 AND principal_id = ?3
            "#,
            params![message_id, emoji, principal_id],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);

    if exists {
        tx.execute(
            "DELETE FROM reactions WHERE message_id = ?1 AND emoji = ?2 AND principal_id = ?3",
            params![message_id, emoji, principal_id],
        )?;
    } else {
        tx.execute(
            r#"
            INSERT INTO reactions (workspace_id, message_id, emoji, principal_id, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
            "#,
            params![workspace_id, message_id, emoji, principal_id, fmt_dt(&Utc::now())],
        )?;
    }
    tx.commit()?;

    get_message(conn, workspace_id, message_id)?
        .ok_or_else(|| CoreError::NotFound(format!("message {message_id}")))
}

pub fn replace_reactions_local(
    conn: &mut Connection,
    workspace_id: &str,
    message_id: &str,
    reactions: &[ReactionSummary],
) -> Result<(), CoreError> {
    let tx = conn.transaction()?;
    replace_message_reactions_tx(&tx, workspace_id, message_id, reactions)?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// FTS5 Search
// ---------------------------------------------------------------------------

/// Escapes arbitrary user search text into a safe FTS5 MATCH expression.
/// Each whitespace-separated token containing alphanumeric characters is quoted
/// and given a prefix wildcard so FTS5 operators (`AND`, `OR`, `NOT`, `NEAR`,
/// `-`, `:`, `"`, etc.) never trigger syntax errors.
pub fn build_safe_fts_query(raw: &str) -> Option<String> {
    let mut terms = Vec::new();
    for token in raw.split_whitespace() {
        let trimmed = token.trim_end_matches('*');
        if !trimmed.chars().any(|c| c.is_alphanumeric()) {
            continue;
        }
        let escaped = trimmed.replace('"', "\"\"");
        terms.push(format!("\"{escaped}\"*"));
    }
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" "))
    }
}

pub fn search_messages(
    conn: &Connection,
    workspace_id: &str,
    query: &str,
    channel_id: Option<&str>,
    limit: usize,
) -> Result<Vec<SearchHit>, CoreError> {
    let Some(fts_query) = build_safe_fts_query(query) else {
        return Ok(Vec::new());
    };
    let effective_limit = limit.clamp(1, 500) as i64;

    let mut stmt = conn.prepare(
        r#"
        SELECT
            m.id, m.workspace_id, m.channel_id, m.thread_root_id, m.author_id,
            m.seq, m.client_nonce, m.blocks_json, m.reply_count, m.latest_reply_at,
            m.edited_at, m.created_at,
            c.name, c.path,
            snippet(messages_fts, 3, '<b>', '</b>', '…', 24) AS snippet,
            bm25(messages_fts) AS rank
        FROM messages_fts
        INNER JOIN messages m
            ON m.id = messages_fts.message_id AND m.workspace_id = messages_fts.workspace_id
        INNER JOIN channels c
            ON c.id = m.channel_id AND c.workspace_id = m.workspace_id
        INNER JOIN workspaces w
            ON w.id = m.workspace_id
        WHERE messages_fts MATCH ?1
          AND messages_fts.workspace_id = ?2
          AND (?3 IS NULL OR messages_fts.channel_id = ?3)
          AND (m.deleted_at IS NULL OR w.compliance_mode = 1)
        ORDER BY rank ASC, m.seq DESC
        LIMIT ?4
        "#,
    )?;

    let rows = stmt.query_map(
        params![fts_query, workspace_id, channel_id, effective_limit],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, u32>(8)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<String>>(10)?,
                row.get::<_, String>(11)?,
                row.get::<_, String>(12)?,
                row.get::<_, String>(13)?,
                row.get::<_, String>(14)?,
                row.get::<_, f64>(15)?,
            ))
        },
    )?;

    let mut hits = Vec::new();
    for r in rows {
        let (
            id,
            ws_id,
            ch_id,
            thread_root_id,
            author_id,
            seq,
            client_nonce,
            blocks_json,
            reply_count,
            latest_reply_at,
            edited_at,
            created_at,
            channel_name,
            channel_path,
            snippet,
            rank,
        ) = r?;
        let reactions = load_reactions_for_message(conn, &id)?;
        let message = Message {
            id,
            workspace_id: ws_id,
            channel_id: ch_id,
            thread_root_id,
            author_id,
            seq,
            client_nonce,
            blocks: serde_json::from_str(&blocks_json)?,
            reactions,
            reply_count,
            latest_reply_at: parse_opt_dt(latest_reply_at),
            edited_at: parse_opt_dt(edited_at),
            created_at: parse_dt(&created_at),
        };
        hits.push(SearchHit {
            message,
            channel_name,
            channel_path,
            snippet,
            rank,
        });
    }

    Ok(hits)
}

// ---------------------------------------------------------------------------
// Attachments
// ---------------------------------------------------------------------------

pub fn insert_attachment(
    conn: &Connection,
    rec: &AttachmentRecord,
    local_path: Option<&str>,
) -> Result<(), CoreError> {
    conn.execute(
        r#"
        INSERT INTO attachments (
            id, workspace_id, channel_id, uploaded_by, filename, mime_type,
            size_bytes, storage_key, sha256, url, local_path, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
        ON CONFLICT(id) DO UPDATE SET
            url = excluded.url,
            storage_key = excluded.storage_key,
            local_path = COALESCE(excluded.local_path, attachments.local_path)
        "#,
        params![
            rec.id,
            rec.workspace_id,
            rec.channel_id,
            rec.uploaded_by,
            rec.filename,
            rec.mime_type,
            rec.size_bytes as i64,
            rec.storage_key,
            rec.sha256,
            rec.url,
            local_path,
            fmt_dt(&rec.created_at),
        ],
    )?;
    Ok(())
}

pub fn list_attachments(
    conn: &Connection,
    workspace_id: &str,
    channel_id: Option<&str>,
) -> Result<Vec<AttachmentRecord>, CoreError> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, workspace_id, channel_id, uploaded_by, filename, mime_type,
               size_bytes, storage_key, sha256, url, created_at
        FROM attachments
        WHERE workspace_id = ?1 AND (?2 IS NULL OR channel_id = ?2)
        ORDER BY created_at ASC
        "#,
    )?;
    let rows = stmt.query_map(params![workspace_id, channel_id], |row| {
        Ok(AttachmentRecord {
            id: row.get(0)?,
            workspace_id: row.get(1)?,
            channel_id: row.get(2)?,
            uploaded_by: row.get(3)?,
            filename: row.get(4)?,
            mime_type: row.get(5)?,
            size_bytes: row.get::<_, i64>(6)? as u64,
            storage_key: row.get(7)?,
            sha256: row.get(8)?,
            url: row.get(9)?,
            created_at: parse_dt(&row.get::<_, String>(10)?),
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Agent Runs & Approvals
// ---------------------------------------------------------------------------

pub fn upsert_agent_run(conn: &Connection, run: &AgentRun) -> Result<(), CoreError> {
    let execution_mode = enum_to_str(&run.execution_mode)?;
    let harness = enum_to_str(&run.harness)?;
    let status = enum_to_str(&run.status)?;
    conn.execute(
        r#"
        INSERT INTO agent_runs (
            id, workspace_id, agent_id, channel_id, thread_root_id, triggered_by,
            execution_mode, harness, status, harness_session_ref, prompt, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
        ON CONFLICT(id) DO UPDATE SET
            status = excluded.status,
            harness_session_ref = COALESCE(excluded.harness_session_ref, agent_runs.harness_session_ref),
            updated_at = excluded.updated_at
        "#,
        params![
            run.id,
            run.workspace_id,
            run.agent_id,
            run.channel_id,
            run.thread_root_id,
            run.triggered_by,
            execution_mode,
            harness,
            status,
            run.harness_session_ref,
            run.prompt,
            fmt_dt(&run.created_at),
            fmt_dt(&run.updated_at),
        ],
    )?;
    Ok(())
}

pub fn list_agent_runs(conn: &Connection, workspace_id: &str) -> Result<Vec<AgentRun>, CoreError> {
    let mut stmt = conn.prepare(
        r#"
        SELECT id, workspace_id, agent_id, channel_id, thread_root_id, triggered_by,
               execution_mode, harness, status, harness_session_ref, prompt, created_at, updated_at
        FROM agent_runs
        WHERE workspace_id = ?1
        ORDER BY created_at ASC
        "#,
    )?;
    let rows = stmt.query_map(params![workspace_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, String>(8)?,
            row.get::<_, Option<String>>(9)?,
            row.get::<_, String>(10)?,
            row.get::<_, String>(11)?,
            row.get::<_, String>(12)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (
            id,
            ws_id,
            agent_id,
            channel_id,
            thread_root_id,
            triggered_by,
            mode,
            harness,
            status,
            session_ref,
            prompt,
            created_at,
            updated_at,
        ) = r?;
        out.push(AgentRun {
            id,
            workspace_id: ws_id,
            agent_id,
            channel_id,
            thread_root_id,
            triggered_by,
            execution_mode: enum_from_str::<AgentExecutionMode>(&mode)?,
            harness: enum_from_str::<AgentHarnessKind>(&harness)?,
            status: enum_from_str::<AgentRunStatus>(&status)?,
            harness_session_ref: session_ref,
            prompt,
            created_at: parse_dt(&created_at),
            updated_at: parse_dt(&updated_at),
        });
    }
    Ok(out)
}

pub fn decide_approval_local(
    conn: &mut Connection,
    workspace_id: &str,
    run_id: &str,
    approval_id: &str,
    approved: bool,
) -> Result<Option<Message>, CoreError> {
    let tx = conn.transaction()?;
    let decider_id = resolve_current_principal_id(&tx, workspace_id)?;
    let now = Utc::now();

    let candidates: Vec<(String, String, String)> = {
        let mut stmt = tx.prepare(
            r#"
            SELECT id, channel_id, blocks_json
            FROM messages
            WHERE workspace_id = ?1 AND deleted_at IS NULL AND blocks_json LIKE ?2
            "#,
        )?;
        let pattern = format!("%{approval_id}%");
        let rows = stmt.query_map(params![workspace_id, pattern], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        list
    };

    let mut matched_message_id: Option<String> = None;
    for (msg_id, channel_id, blocks_json) in candidates {
        let mut blocks: Vec<MessageBlock> = serde_json::from_str(&blocks_json)?;
        let mut changed = false;
        for block in &mut blocks {
            if let MessageBlock::ApprovalCard {
                run_id: b_run,
                approval_id: b_appr,
                status,
                decided_by,
                decided_at,
                ..
            } = block
            {
                if b_run == run_id && b_appr == approval_id {
                    *status = if approved {
                        ApprovalStatus::Approved
                    } else {
                        ApprovalStatus::Denied
                    };
                    *decided_by = Some(decider_id.clone());
                    *decided_at = Some(now);
                    changed = true;
                }
            }
        }
        if changed {
            let updated_json = serde_json::to_string(&blocks)?;
            tx.execute(
                "UPDATE messages SET blocks_json = ?3 WHERE workspace_id = ?1 AND id = ?2",
                params![workspace_id, msg_id, updated_json],
            )?;
            fts_upsert(&tx, &msg_id, workspace_id, &channel_id, &blocks)?;
            matched_message_id = Some(msg_id);
            break;
        }
    }

    // Update associated agent_run status if recorded.
    let next_run_status = if approved {
        enum_to_str(&AgentRunStatus::Running)?
    } else {
        enum_to_str(&AgentRunStatus::Cancelled)?
    };
    tx.execute(
        "UPDATE agent_runs SET status = ?3, updated_at = ?4 WHERE workspace_id = ?1 AND id = ?2",
        params![workspace_id, run_id, next_run_status, fmt_dt(&now)],
    )?;

    tx.commit()?;

    match matched_message_id {
        Some(mid) => get_message(conn, workspace_id, &mid),
        None => Ok(None),
    }
}

// ---------------------------------------------------------------------------
// UI Profiles & Workspace Snapshots
// ---------------------------------------------------------------------------

pub fn upsert_ui_profile(conn: &Connection, profile: &UiProfile) -> Result<(), CoreError> {
    let tokens_json = serde_json::to_string(&profile.theme_tokens)?;
    let layout_json = profile
        .layout_tree
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    conn.execute(
        r#"
        INSERT INTO ui_profiles (
            workspace_id, principal_id, theme_name, theme_tokens_json, custom_css,
            sidebar_width, thread_width, layout_tree_json, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        ON CONFLICT(workspace_id, principal_id) DO UPDATE SET
            theme_name = excluded.theme_name,
            theme_tokens_json = excluded.theme_tokens_json,
            custom_css = excluded.custom_css,
            sidebar_width = excluded.sidebar_width,
            thread_width = excluded.thread_width,
            layout_tree_json = excluded.layout_tree_json,
            updated_at = excluded.updated_at
        "#,
        params![
            profile.workspace_id,
            profile.principal_id,
            profile.theme_name,
            tokens_json,
            profile.custom_css,
            profile.sidebar_width,
            profile.thread_width,
            layout_json,
            fmt_dt(&profile.updated_at),
        ],
    )?;
    Ok(())
}

pub fn get_ui_profile(conn: &Connection, workspace_id: &str) -> Result<UiProfile, CoreError> {
    let _ = get_workspace(conn, workspace_id)?;
    let principal_id = resolve_current_principal_id(conn, workspace_id)?;
    let row_opt = conn
        .query_row(
            r#"
            SELECT principal_id, workspace_id, theme_name, theme_tokens_json, custom_css,
                   sidebar_width, thread_width, layout_tree_json, updated_at
            FROM ui_profiles
            WHERE workspace_id = ?1 AND principal_id = ?2
            "#,
            params![workspace_id, principal_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, u32>(5)?,
                    row.get::<_, u32>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, String>(8)?,
                ))
            },
        )
        .optional()?;

    match row_opt {
        Some((
            pid,
            ws_id,
            theme_name,
            tokens_json,
            custom_css,
            sidebar_width,
            thread_width,
            layout_json,
            updated_at,
        )) => Ok(UiProfile {
            principal_id: pid,
            workspace_id: ws_id,
            theme_name,
            theme_tokens: serde_json::from_str(&tokens_json).unwrap_or_default(),
            custom_css,
            sidebar_width,
            thread_width,
            layout_tree: layout_json
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?,
            updated_at: parse_dt(&updated_at),
        }),
        None => Ok(UiProfile::default_for(principal_id, workspace_id.to_string())),
    }
}

pub fn save_ui_profile_local(
    conn: &Connection,
    workspace_id: &str,
    req: UpdateUiProfileRequest,
) -> Result<UiProfile, CoreError> {
    let _ = get_workspace(conn, workspace_id)?;
    let principal_id = resolve_current_principal_id(conn, workspace_id)?;
    let profile = UiProfile {
        principal_id,
        workspace_id: workspace_id.to_string(),
        theme_name: req.theme_name,
        theme_tokens: req.theme_tokens,
        custom_css: req.custom_css,
        sidebar_width: req.sidebar_width,
        thread_width: req.thread_width,
        layout_tree: req.layout_tree,
        updated_at: Utc::now(),
    };
    upsert_ui_profile(conn, &profile)?;
    Ok(profile)
}

pub fn get_workspace_snapshot(
    conn: &Connection,
    workspace_id: &str,
) -> Result<WorkspaceSnapshot, CoreError> {
    let workspace = get_workspace(conn, workspace_id)?;
    let principals = list_principals(conn, workspace_id)?;
    let current_id = resolve_current_principal_id(conn, workspace_id)?;
    let current_principal = principals
        .iter()
        .find(|p| p.id == current_id)
        .cloned()
        .or_else(|| principals.first().cloned())
        .ok_or_else(|| CoreError::NotFound(format!("current principal in {workspace_id}")))?;
    let channels = list_channels(conn, workspace_id)?;
    let agent_configs = list_agent_configs(conn, workspace_id)?;
    let ui_profile = get_ui_profile(conn, workspace_id)?;

    Ok(WorkspaceSnapshot {
        workspace,
        current_principal,
        principals,
        channels,
        agent_configs,
        ui_profile,
    })
}
