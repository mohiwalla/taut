use std::collections::BTreeMap;

use chrono::Utc;
use rusqlite::Connection;
use serde_json::json;
use taut_protocol::{
    AgentConfig, AgentExecutionMode, AgentHarnessKind, AgentRun, AgentRunStatus, ApprovalStatus,
    Channel, Message, MessageBlock, PresenceStatus, Principal, PrincipalKind, ReactionSummary,
    ToolCallStatus, UiProfile, Workspace,
};

use crate::db;
use crate::error::CoreError;
use crate::models::{SessionRecord, WorkspaceSnapshot};

pub const DEMO_WORKSPACE_ID: &str = "ws_taut_hq";
pub const DEMO_SECOND_WORKSPACE_ID: &str = "ws_oss_lab";

/// Idempotently seeds rich multi-workspace offline demo data so the desktop app launches
/// instantaneously with nested channels, private ACL overrides, DMs, Codex & T3 Code agents,
/// diffs, tool calls, approval cards, threads, reactions, and UI profiles.
pub fn seed_demo_workspace(conn: &mut Connection) -> Result<WorkspaceSnapshot, CoreError> {
    if db::get_workspace(conn, DEMO_WORKSPACE_ID).is_ok() {
        return db::get_workspace_snapshot(conn, DEMO_WORKSPACE_ID);
    }

    let now = Utc::now();

    // -----------------------------------------------------------------------
    // Workspace 1: Taut Engineering
    // -----------------------------------------------------------------------
    let ws1 = Workspace {
        id: DEMO_WORKSPACE_ID.to_string(),
        name: "Taut Engineering".to_string(),
        slug: "taut-eng".to_string(),
        server_url: "http://localhost:3030".to_string(),
        edit_history_visible: true,
        compliance_mode: false,
        created_at: now,
    };
    db::upsert_workspace(conn, &ws1)?;

    let p_you = Principal {
        id: "u_kamal".to_string(),
        workspace_id: ws1.id.clone(),
        kind: PrincipalKind::Human,
        handle: "kamal".to_string(),
        display_name: "Kamal".to_string(),
        avatar_url: None,
        status: PresenceStatus::Online,
        status_text: Some("Shipping Taut v0".to_string()),
        metadata: json!({}),
        created_at: now,
    };
    let p_maya = Principal {
        id: "u_maya".to_string(),
        workspace_id: ws1.id.clone(),
        kind: PrincipalKind::Human,
        handle: "maya".to_string(),
        display_name: "Maya Lin".to_string(),
        avatar_url: None,
        status: PresenceStatus::Online,
        status_text: Some("Reviewing FTS5 benchmarks".to_string()),
        metadata: json!({}),
        created_at: now,
    };
    let p_codex = Principal {
        id: "a_codex".to_string(),
        workspace_id: ws1.id.clone(),
        kind: PrincipalKind::Agent,
        handle: "codex".to_string(),
        display_name: "Codex".to_string(),
        avatar_url: None,
        status: PresenceStatus::Online,
        status_text: Some("Local paired · ACP".to_string()),
        metadata: json!({ "harness": "codex", "execution_mode": "local_paired" }),
        created_at: now,
    };
    let p_t3code = Principal {
        id: "a_t3code".to_string(),
        workspace_id: ws1.id.clone(),
        kind: PrincipalKind::Agent,
        handle: "t3code".to_string(),
        display_name: "T3 Code".to_string(),
        avatar_url: None,
        status: PresenceStatus::Online,
        status_text: Some("Local paired · MCP".to_string()),
        metadata: json!({ "harness": "t3_code", "execution_mode": "local_paired" }),
        created_at: now,
    };

    for p in [&p_you, &p_maya, &p_codex, &p_t3code] {
        db::upsert_principal(conn, p)?;
    }

    // Local offline session (empty token => stays offline until connected to a live server).
    db::upsert_session(
        conn,
        &SessionRecord {
            workspace_id: ws1.id.clone(),
            token: String::new(),
            server_url: String::new(),
            principal_id: p_you.id.clone(),
            sync_cursor: 10,
            updated_at: now,
        },
    )?;

    db::upsert_agent_config(
        conn,
        &AgentConfig {
            principal_id: p_codex.id.clone(),
            workspace_id: ws1.id.clone(),
            owner_principal_id: p_you.id.clone(),
            execution_mode: AgentExecutionMode::LocalPaired,
            harness: AgentHarnessKind::Codex,
            model: Some("gpt-5.3-codex".to_string()),
            capabilities: vec!["code_diff".into(), "shell".into(), "mcp".into()],
            endpoint_url: None,
            command: Some("codex".to_string()),
        },
    )?;
    db::upsert_agent_config(
        conn,
        &AgentConfig {
            principal_id: p_t3code.id.clone(),
            workspace_id: ws1.id.clone(),
            owner_principal_id: p_you.id.clone(),
            execution_mode: AgentExecutionMode::LocalPaired,
            harness: AgentHarnessKind::T3Code,
            model: Some("claude-sonnet-4".to_string()),
            capabilities: vec!["code_diff".into(), "ui_customize".into(), "mcp".into()],
            endpoint_url: None,
            command: Some("t3code".to_string()),
        },
    )?;

    let ch_general = Channel {
        id: "ch_general".into(),
        workspace_id: ws1.id.clone(),
        parent_id: None,
        path: "general".into(),
        slug: "general".into(),
        name: "general".into(),
        topic: Some("Company-wide announcements & releases".into()),
        is_private: false,
        inherit_parent_acl: true,
        is_dm: false,
        unread_count: 0,
        mention_count: 0,
        archived_at: None,
        created_at: now,
    };
    let ch_eng = Channel {
        id: "ch_eng".into(),
        workspace_id: ws1.id.clone(),
        parent_id: None,
        path: "engineering".into(),
        slug: "engineering".into(),
        name: "engineering".into(),
        topic: Some("Core Rust, Tauri v2, and local-first architecture".into()),
        is_private: false,
        inherit_parent_acl: true,
        is_dm: false,
        unread_count: 2,
        mention_count: 1,
        archived_at: None,
        created_at: now,
    };
    let ch_backend = Channel {
        id: "ch_backend".into(),
        workspace_id: ws1.id.clone(),
        parent_id: Some(ch_eng.id.clone()),
        path: "engineering.backend".into(),
        slug: "backend".into(),
        name: "backend".into(),
        topic: Some("Axum, PostgreSQL ltree, and cursor sync".into()),
        is_private: false,
        inherit_parent_acl: true,
        is_dm: false,
        unread_count: 1,
        mention_count: 0,
        archived_at: None,
        created_at: now,
    };
    let ch_sync = Channel {
        id: "ch_sync".into(),
        workspace_id: ws1.id.clone(),
        parent_id: Some(ch_backend.id.clone()),
        path: "engineering.backend.sync".into(),
        slug: "sync".into(),
        name: "sync".into(),
        topic: Some("SQLite FTS5 mirror and catch-up cursors".into()),
        is_private: false,
        inherit_parent_acl: true,
        is_dm: false,
        unread_count: 0,
        mention_count: 0,
        archived_at: None,
        created_at: now,
    };
    let ch_agents = Channel {
        id: "ch_agents".into(),
        workspace_id: ws1.id.clone(),
        parent_id: Some(ch_eng.id.clone()),
        path: "engineering.agents".into(),
        slug: "agents".into(),
        name: "agents".into(),
        topic: Some("ACP + MCP harnesses, Codex & T3 Code runs".into()),
        is_private: false,
        inherit_parent_acl: true,
        is_dm: false,
        unread_count: 0,
        mention_count: 0,
        archived_at: None,
        created_at: now,
    };
    let ch_security = Channel {
        id: "ch_security".into(),
        workspace_id: ws1.id.clone(),
        parent_id: Some(ch_eng.id.clone()),
        path: "engineering.security".into(),
        slug: "security".into(),
        name: "security".into(),
        topic: Some("Private subchannel with overridden ACL".into()),
        is_private: true,
        inherit_parent_acl: false,
        is_dm: false,
        unread_count: 0,
        mention_count: 0,
        archived_at: None,
        created_at: now,
    };
    let dm_maya = Channel {
        id: "dm_maya".into(),
        workspace_id: ws1.id.clone(),
        parent_id: None,
        path: "dm_maya".into(),
        slug: "dm_maya".into(),
        name: "Maya Lin".into(),
        topic: None,
        is_private: true,
        inherit_parent_acl: false,
        is_dm: true,
        unread_count: 0,
        mention_count: 0,
        archived_at: None,
        created_at: now,
    };
    let dm_codex = Channel {
        id: "dm_codex".into(),
        workspace_id: ws1.id.clone(),
        parent_id: None,
        path: "dm_codex".into(),
        slug: "dm_codex".into(),
        name: "Codex (Local Agent)".into(),
        topic: None,
        is_private: true,
        inherit_parent_acl: false,
        is_dm: true,
        unread_count: 0,
        mention_count: 0,
        archived_at: None,
        created_at: now,
    };

    for ch in [
        &ch_general,
        &ch_eng,
        &ch_backend,
        &ch_sync,
        &ch_agents,
        &ch_security,
        &dm_maya,
        &dm_codex,
    ] {
        db::upsert_channel(conn, ch)?;
    }

    let seed_run = AgentRun {
        id: "run_seed_1".into(),
        workspace_id: ws1.id.clone(),
        agent_id: p_codex.id.clone(),
        channel_id: ch_eng.id.clone(),
        thread_root_id: None,
        triggered_by: p_you.id.clone(),
        execution_mode: AgentExecutionMode::LocalPaired,
        harness: AgentHarnessKind::Codex,
        status: AgentRunStatus::WaitingApproval,
        harness_session_ref: Some("acp://codex/seed-1".into()),
        prompt: "Add GIST index for ltree channel reparenting and run taut-core tests".into(),
        created_at: now,
        updated_at: now,
    };
    db::upsert_agent_run(conn, &seed_run)?;

    let seed_messages = vec![
        Message {
            id: "msg_1".into(),
            workspace_id: ws1.id.clone(),
            channel_id: ch_eng.id.clone(),
            thread_root_id: None,
            author_id: p_maya.id.clone(),
            seq: 1,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Local FTS5 search over 10,000 messages is hitting **4.2 ms p99** in `taut-core`. Channel switches are under **12 ms** — zero Electron tax.".into(),
            }],
            reactions: vec![ReactionSummary {
                emoji: "⚡".into(),
                count: 2,
                principal_ids: vec![p_you.id.clone(), p_maya.id.clone()],
            }],
            reply_count: 0, // incremented as replies insert below
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
        Message {
            id: "msg_2".into(),
            workspace_id: ws1.id.clone(),
            channel_id: ch_eng.id.clone(),
            thread_root_id: None,
            author_id: p_codex.id.clone(),
            seq: 2,
            client_nonce: None,
            blocks: vec![
                MessageBlock::Markdown {
                    text: "Prepared the `ltree` channel reparenting patch and ran the migration tests.".into(),
                },
                MessageBlock::AgentToolCall {
                    run_id: seed_run.id.clone(),
                    call_id: "tc_1".into(),
                    tool_name: "cargo_test".into(),
                    status: ToolCallStatus::Succeeded,
                    summary: "cargo test -p taut-core — passed in 0.41s".into(),
                    input: json!({ "package": "taut-core" }),
                    output: Some(json!({ "passed": 14, "failed": 0 })),
                    duration_ms: Some(410),
                },
                MessageBlock::CodeDiff {
                    file_path: "crates/taut-server/migrations/0001_init.sql".into(),
                    language: Some("sql".into()),
                    unified_diff: "@@ -14,3 +14,5 @@\n CREATE EXTENSION IF NOT EXISTS ltree;\n+CREATE INDEX idx_channels_path_gist ON channels USING GIST (path);\n+CREATE INDEX idx_messages_channel_seq ON messages (channel_id, seq);".into(),
                    additions: 2,
                    deletions: 0,
                },
                MessageBlock::ApprovalCard {
                    run_id: seed_run.id.clone(),
                    approval_id: "appr_seed_1".into(),
                    title: "Apply migration & restart local taut-server".into(),
                    description: "Writes 0001_init.sql and runs sqlx migrate against local Postgres.".into(),
                    action_kind: "local_command".into(),
                    scope: Some("crates/taut-server".into()),
                    status: ApprovalStatus::Pending,
                    decided_by: None,
                    decided_at: None,
                },
            ],
            reactions: vec![ReactionSummary {
                emoji: "🚀".into(),
                count: 1,
                principal_ids: vec![p_you.id.clone()],
            }],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
        Message {
            id: "msg_3".into(),
            workspace_id: ws1.id.clone(),
            channel_id: ch_eng.id.clone(),
            thread_root_id: None,
            author_id: p_you.id.clone(),
            seq: 3,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Try pressing `Up` in the composer to inline-edit this message with no time limit, `Cmd/Ctrl+K` for the Quick Switcher, or `Cmd/Ctrl+G` for local FTS5 search.".into(),
            }],
            reactions: vec![],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
        Message {
            id: "msg_4".into(),
            workspace_id: ws1.id.clone(),
            channel_id: ch_eng.id.clone(),
            thread_root_id: Some("msg_1".into()),
            author_id: p_you.id.clone(),
            seq: 4,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Does hard delete also purge the FTS5 index immediately?".into(),
            }],
            reactions: vec![],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
        Message {
            id: "msg_5".into(),
            workspace_id: ws1.id.clone(),
            channel_id: ch_eng.id.clone(),
            thread_root_id: Some("msg_1".into()),
            author_id: p_maya.id.clone(),
            seq: 5,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Yes — unless `compliance_mode` is enabled on the workspace, `DELETE` purges `messages`, `message_revisions`, and `messages_fts` atomically.".into(),
            }],
            reactions: vec![ReactionSummary {
                emoji: "✅".into(),
                count: 1,
                principal_ids: vec![p_you.id.clone()],
            }],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
        Message {
            id: "msg_6".into(),
            workspace_id: ws1.id.clone(),
            channel_id: ch_general.id.clone(),
            thread_root_id: None,
            author_id: p_you.id.clone(),
            seq: 6,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Welcome to **Taut** — self-hostable, local-first, Rust + `@ui-sdk` team chat with nested channels and first-class agents.".into(),
            }],
            reactions: vec![],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
        Message {
            id: "msg_7".into(),
            workspace_id: ws1.id.clone(),
            channel_id: ch_sync.id.clone(),
            thread_root_id: None,
            author_id: p_t3code.id.clone(),
            seq: 7,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Cursor catch-up sync verified: reconnect replays only `seq > sync_cursor` and deduplicates optimistic `client_nonce` sends.".into(),
            }],
            reactions: vec![],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
        Message {
            id: "msg_8".into(),
            workspace_id: ws1.id.clone(),
            channel_id: ch_agents.id.clone(),
            thread_root_id: None,
            author_id: p_t3code.id.clone(),
            seq: 8,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "T3 Code and Codex harnesses are paired locally. Mention `@codex` or `@t3code` in any channel to stream tool calls and diff cards.".into(),
            }],
            reactions: vec![],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
        Message {
            id: "msg_9".into(),
            workspace_id: ws1.id.clone(),
            channel_id: ch_security.id.clone(),
            thread_root_id: None,
            author_id: p_maya.id.clone(),
            seq: 9,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "This private subchannel sets `inherit_parent_acl = false` under `engineering.security`.".into(),
            }],
            reactions: vec![],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
    ];

    for msg in &seed_messages {
        db::upsert_message_with_dedup(conn, msg, true)?;
    }

    let mut ws1_tokens = BTreeMap::new();
    ws1_tokens.insert("--taut-accent".into(), "#1d9bd1".into());
    ws1_tokens.insert("--taut-bg".into(), "#1a1d21".into());
    ws1_tokens.insert("--taut-sidebar-bg".into(), "#191b1e".into());
    ws1_tokens.insert("--taut-surface".into(), "#222529".into());
    db::upsert_ui_profile(
        conn,
        &UiProfile {
            principal_id: p_you.id.clone(),
            workspace_id: ws1.id.clone(),
            theme_name: "taut-dark".into(),
            theme_tokens: ws1_tokens,
            custom_css: String::new(),
            sidebar_width: 264,
            thread_width: 390,
            layout_tree: None,
            updated_at: now,
        },
    )?;

    // -----------------------------------------------------------------------
    // Workspace 2: Open Agent Lab (multi-workspace isolation demo)
    // -----------------------------------------------------------------------
    let ws2 = Workspace {
        id: DEMO_SECOND_WORKSPACE_ID.to_string(),
        name: "Open Agent Lab".to_string(),
        slug: "agent-lab".to_string(),
        server_url: "https://lab.taut.local".to_string(),
        edit_history_visible: false,
        compliance_mode: false,
        created_at: now + chrono::Duration::seconds(1),
    };
    db::upsert_workspace(conn, &ws2)?;

    let mut p_lab_you = p_you.clone();
    p_lab_you.workspace_id = ws2.id.clone();
    db::upsert_principal(conn, &p_lab_you)?;

    db::upsert_session(
        conn,
        &SessionRecord {
            workspace_id: ws2.id.clone(),
            token: String::new(),
            server_url: String::new(),
            principal_id: p_lab_you.id.clone(),
            sync_cursor: 1,
            updated_at: now,
        },
    )?;

    let ch_lab_general = Channel {
        id: "ch_lab_general".into(),
        workspace_id: ws2.id.clone(),
        parent_id: None,
        path: "general".into(),
        slug: "general".into(),
        name: "general".into(),
        topic: Some("Open Agent Lab workspace".into()),
        is_private: false,
        inherit_parent_acl: true,
        is_dm: false,
        unread_count: 0,
        mention_count: 0,
        archived_at: None,
        created_at: now,
    };
    db::upsert_channel(conn, &ch_lab_general)?;

    db::upsert_message_with_dedup(
        conn,
        &Message {
            id: "msg_lab_1".into(),
            workspace_id: ws2.id.clone(),
            channel_id: ch_lab_general.id.clone(),
            thread_root_id: None,
            author_id: p_lab_you.id.clone(),
            seq: 1,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Switched to **Open Agent Lab** (`https://lab.taut.local`) — multi-server workspace switching works locally with zero reload.".into(),
            }],
            reactions: vec![],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        },
        true,
    )?;

    let mut ws2_tokens = BTreeMap::new();
    ws2_tokens.insert("--taut-accent".into(), "#10b981".into());
    ws2_tokens.insert("--taut-bg".into(), "#0f1514".into());
    ws2_tokens.insert("--taut-sidebar-bg".into(), "#131c1a".into());
    ws2_tokens.insert("--taut-surface".into(), "#182422".into());
    db::upsert_ui_profile(
        conn,
        &UiProfile {
            principal_id: p_lab_you.id,
            workspace_id: ws2.id.clone(),
            theme_name: "taut-emerald".into(),
            theme_tokens: ws2_tokens,
            custom_css: String::new(),
            sidebar_width: 264,
            thread_width: 380,
            layout_tree: None,
            updated_at: now,
        },
    )?;

    db::get_workspace_snapshot(conn, DEMO_WORKSPACE_ID)
}
