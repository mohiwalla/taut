use std::collections::BTreeMap;
use std::time::Instant;

use chrono::Utc;
use taut_core::{CoreError, DEMO_SECOND_WORKSPACE_ID, DEMO_WORKSPACE_ID, TautCore};
use taut_protocol::{
    AgentExecutionMode, AgentHarnessKind, AgentRun, AgentRunStatus, ApprovalDecisionRequest,
    ApprovalStatus, ChannelDeleteStrategy, CreateChannelRequest, LayoutNode, Message, MessageBlock,
    SendMessageRequest, SplitDirection, SyncEnvelope, SyncEvent, UpdateUiProfileRequest, new_id,
};

fn md(text: &str) -> Vec<MessageBlock> {
    vec![MessageBlock::Markdown {
        text: text.to_string(),
    }]
}

#[tokio::test]
async fn seed_demo_workspace_is_idempotent_and_multi_workspace() {
    let core = TautCore::open_in_memory().unwrap();
    let snap1 = core.seed_demo_workspace().unwrap();
    let snap2 = core.seed_demo_workspace().unwrap();

    assert_eq!(snap1.workspace.id, DEMO_WORKSPACE_ID);
    assert_eq!(snap1.channels.len(), snap2.channels.len());
    assert_eq!(snap1.principals.len(), snap2.principals.len());
    assert_eq!(snap1.agent_configs.len(), 2);

    // Nested channels & private ACL override exist
    let paths: Vec<&str> = snap1.channels.iter().map(|c| c.path.as_str()).collect();
    assert!(paths.contains(&"engineering"));
    assert!(paths.contains(&"engineering.backend"));
    assert!(paths.contains(&"engineering.backend.sync"));
    assert!(paths.contains(&"engineering.agents"));
    assert!(paths.contains(&"engineering.security"));
    let sec = snap1
        .channels
        .iter()
        .find(|c| c.path == "engineering.security")
        .unwrap();
    assert!(sec.is_private);
    assert!(!sec.inherit_parent_acl);

    // DMs exist
    assert!(snap1.channels.iter().any(|c| c.is_dm && c.id == "dm_maya"));
    assert!(snap1.channels.iter().any(|c| c.is_dm && c.id == "dm_codex"));

    // Thread replies updated root reply_count
    let eng_msgs = core.list_messages(DEMO_WORKSPACE_ID, "ch_eng", None).unwrap();
    let root = eng_msgs.iter().find(|m| m.id == "msg_1").unwrap();
    assert_eq!(root.reply_count, 2);
    let replies = core
        .list_messages(DEMO_WORKSPACE_ID, "ch_eng", Some("msg_1"))
        .unwrap();
    assert_eq!(replies.len(), 2);

    // Two workspaces seeded and isolated
    let workspaces = core.list_workspaces().unwrap();
    assert_eq!(workspaces.len(), 2);
    let lab_snap = core.get_workspace_snapshot(DEMO_SECOND_WORKSPACE_ID).unwrap();
    assert_eq!(lab_snap.workspace.name, "Open Agent Lab");
    assert_eq!(lab_snap.ui_profile.theme_name, "taut-emerald");
}

#[tokio::test]
async fn nested_channel_create_move_cascade_and_reparent_delete() {
    let core = TautCore::open_in_memory().unwrap();
    core.seed_demo_workspace().unwrap();
    let ws = DEMO_WORKSPACE_ID;

    // Create a 3-level nested subtree: platform -> storage -> sqlite
    let platform = core
        .create_channel(CreateChannelRequest {
            workspace_id: ws.into(),
            parent_id: None,
            name: "platform".into(),
            slug: None,
            topic: Some("Platform root".into()),
            is_private: false,
            inherit_parent_acl: true,
            is_dm: false,
        })
        .await
        .unwrap();
    assert_eq!(platform.path, "platform");

    let storage = core
        .create_channel(CreateChannelRequest {
            workspace_id: ws.into(),
            parent_id: Some(platform.id.clone()),
            name: "storage".into(),
            slug: None,
            topic: None,
            is_private: false,
            inherit_parent_acl: true,
            is_dm: false,
        })
        .await
        .unwrap();
    assert_eq!(storage.path, "platform.storage");

    let sqlite = core
        .create_channel(CreateChannelRequest {
            workspace_id: ws.into(),
            parent_id: Some(storage.id.clone()),
            name: "SQLite FTS5".into(),
            slug: None,
            topic: None,
            is_private: false,
            inherit_parent_acl: true,
            is_dm: false,
        })
        .await
        .unwrap();
    assert_eq!(sqlite.path, "platform.storage.sqlite_fts5");

    // Cycle detection: moving platform under its own descendant must fail
    let cycle_err = core
        .move_channel(ws, &platform.id, Some(sqlite.id.clone()))
        .await
        .unwrap_err();
    assert!(matches!(cycle_err, CoreError::Validation(_)));

    // Move `storage` subtree under `engineering` (`ch_eng`)
    let moved_storage = core
        .move_channel(ws, &storage.id, Some("ch_eng".into()))
        .await
        .unwrap();
    assert_eq!(moved_storage.path, "engineering.storage");
    assert_eq!(moved_storage.parent_id.as_deref(), Some("ch_eng"));

    // Verify descendant `sqlite` path was updated automatically
    let channels = core.list_channels(ws).unwrap();
    let updated_sqlite = channels.iter().find(|c| c.id == sqlite.id).unwrap();
    assert_eq!(updated_sqlite.path, "engineering.storage.sqlite_fts5");

    // Seed messages in both `storage` and `sqlite` to test FTS5 purge behavior
    core.send_message(
        ws,
        SendMessageRequest {
            channel_id: storage.id.clone(),
            thread_root_id: None,
            client_nonce: None,
            blocks: md("uniquestoragetoken alpha"),
        },
    )
    .await
    .unwrap();
    core.send_message(
        ws,
        SendMessageRequest {
            channel_id: sqlite.id.clone(),
            thread_root_id: None,
            client_nonce: None,
            blocks: md("uniquesqlitetoken beta"),
        },
    )
    .await
    .unwrap();

    // ReparentToParent delete of `storage`: `sqlite` moves up under `ch_eng`,
    // `storage` message is purged from FTS5, `sqlite` message survives!
    core.delete_channel(ws, &storage.id, ChannelDeleteStrategy::ReparentToParent)
        .await
        .unwrap();

    let channels = core.list_channels(ws).unwrap();
    assert!(channels.iter().all(|c| c.id != storage.id));
    let reparented_sqlite = channels.iter().find(|c| c.id == sqlite.id).unwrap();
    assert_eq!(reparented_sqlite.parent_id.as_deref(), Some("ch_eng"));
    assert_eq!(reparented_sqlite.path, "engineering.sqlite_fts5");

    assert!(
        core.search_messages(ws, "uniquestoragetoken", None, 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        core.search_messages(ws, "uniquesqlitetoken", None, 10)
            .unwrap()
            .len(),
        1
    );

    // Cascade delete of `ch_backend` (`engineering.backend` + `engineering.backend.sync`)
    core.send_message(
        ws,
        SendMessageRequest {
            channel_id: "ch_sync".into(),
            thread_root_id: None,
            client_nonce: None,
            blocks: md("cascadepurgesynctoken gamma"),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        core.search_messages(ws, "cascadepurgesynctoken", None, 10)
            .unwrap()
            .len(),
        1
    );

    core.delete_channel(ws, "ch_backend", ChannelDeleteStrategy::Cascade)
        .await
        .unwrap();

    let channels = core.list_channels(ws).unwrap();
    assert!(channels.iter().all(|c| c.id != "ch_backend"));
    assert!(channels.iter().all(|c| c.id != "ch_sync"));
    assert!(
        core.search_messages(ws, "cascadepurgesynctoken", None, 10)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn unlimited_edit_revisions_and_hard_delete_vs_compliance_mode() {
    let core = TautCore::open_in_memory().unwrap();
    core.seed_demo_workspace().unwrap();
    let ws = DEMO_WORKSPACE_ID;

    let msg = core
        .send_message(
            ws,
            SendMessageRequest {
                channel_id: "ch_general".into(),
                thread_root_id: None,
                client_nonce: None,
                blocks: md("original_zephyr_phrase v1"),
            },
        )
        .await
        .unwrap();

    // Edit #1
    let edited1 = core
        .edit_message(ws, &msg.id, md("revised_quasar_phrase v2"))
        .await
        .unwrap();
    assert!(edited1.edited_at.is_some());

    // Edit #2
    let edited2 = core
        .edit_message(ws, &msg.id, md("final_nebula_phrase v3"))
        .await
        .unwrap();
    assert!(edited2.edited_at.is_some());

    // Revisions recorded because edit_history_visible == true
    let revisions = core.list_message_revisions(ws, &msg.id).unwrap();
    assert_eq!(revisions.len(), 2);
    assert_eq!(revisions[0].blocks, md("original_zephyr_phrase v1"));
    assert_eq!(revisions[1].blocks, md("revised_quasar_phrase v2"));

    // FTS5 reflects latest content only
    assert!(
        core.search_messages(ws, "original_zephyr_phrase", None, 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        core.search_messages(ws, "final_nebula_phrase", None, 10)
            .unwrap()
            .len(),
        1
    );

    // Hard delete when compliance_mode == false purges message, revisions, and FTS5 row
    core.delete_message(ws, &msg.id).await.unwrap();
    assert_eq!(core.count_fts_rows_for_message(&msg.id).unwrap(), 0);
    assert!(core.list_message_revisions(ws, &msg.id).unwrap().is_empty());
    assert!(
        core.search_messages(ws, "final_nebula_phrase", None, 10)
            .unwrap()
            .is_empty()
    );

    // Now enable compliance_mode == true and delete another edited message
    core.update_workspace_policy(ws, true, true).unwrap();
    let cmsg = core
        .send_message(
            ws,
            SendMessageRequest {
                channel_id: "ch_general".into(),
                thread_root_id: None,
                client_nonce: None,
                blocks: md("compliance_audit_v1"),
            },
        )
        .await
        .unwrap();
    core.edit_message(ws, &cmsg.id, md("compliance_audit_v2"))
        .await
        .unwrap();
    core.delete_message(ws, &cmsg.id).await.unwrap();

    // Hidden from normal channel timeline...
    let timeline = core.list_messages(ws, "ch_general", None).unwrap();
    assert!(timeline.iter().all(|m| m.id != cmsg.id));
    // ...but FTS5 row and revision history are preserved under compliance_mode!
    assert_eq!(core.count_fts_rows_for_message(&cmsg.id).unwrap(), 1);
    assert_eq!(core.list_message_revisions(ws, &cmsg.id).unwrap().len(), 1);
    assert_eq!(
        core.search_messages(ws, "compliance_audit_v2", None, 10)
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn optimistic_send_client_nonce_dedup_reactions_and_approvals() {
    let core = TautCore::open_in_memory().unwrap();
    core.seed_demo_workspace().unwrap();
    let ws = DEMO_WORKSPACE_ID;

    let mut rx = core.subscribe();

    // Optimistic send with explicit client_nonce
    let nonce = "nonce-dedup-42".to_string();
    let first = core
        .send_message(
            ws,
            SendMessageRequest {
                channel_id: "ch_general".into(),
                thread_root_id: None,
                client_nonce: Some(nonce.clone()),
                blocks: md("Idempotent delivery test"),
            },
        )
        .await
        .unwrap();

    // Re-sending with same client_nonce returns the exact same message
    let second = core
        .send_message(
            ws,
            SendMessageRequest {
                channel_id: "ch_general".into(),
                thread_root_id: None,
                client_nonce: Some(nonce.clone()),
                blocks: md("Idempotent delivery test"),
            },
        )
        .await
        .unwrap();
    assert_eq!(first.id, second.id);

    // Server echo arriving with a server-assigned ID and same client_nonce reconciles without duplicate
    let mut remote_echo = first.clone();
    remote_echo.id = "srv_msg_999".into();
    remote_echo.seq = 500;
    let reconciled = core.insert_remote_message(remote_echo).unwrap();
    assert_eq!(reconciled.id, "srv_msg_999");

    let msgs = core.list_messages(ws, "ch_general", None).unwrap();
    let matching: Vec<_> = msgs
        .iter()
        .filter(|m| m.client_nonce.as_deref() == Some(nonce.as_str()))
        .collect();
    assert_eq!(matching.len(), 1);
    assert_eq!(matching[0].id, "srv_msg_999");

    // Toggle reaction on/off
    let reacted = core.toggle_reaction(ws, "srv_msg_999", "🔥").await.unwrap();
    assert_eq!(reacted.reactions.len(), 1);
    assert_eq!(reacted.reactions[0].emoji, "🔥");
    assert_eq!(reacted.reactions[0].count, 1);

    let unreacted = core.toggle_reaction(ws, "srv_msg_999", "🔥").await.unwrap();
    assert!(unreacted.reactions.is_empty());

    // Approval card decision updates block and emits MessageUpdated
    let decided = core
        .decide_approval(
            ws,
            ApprovalDecisionRequest {
                run_id: "run_seed_1".into(),
                approval_id: "appr_seed_1".into(),
                approved: true,
                comment: Some("LGTM".into()),
            },
        )
        .await
        .unwrap()
        .expect("seeded approval card should match");

    let approved_card = decided.blocks.iter().find_map(|b| match b {
        MessageBlock::ApprovalCard {
            approval_id,
            status,
            decided_by,
            ..
        } if approval_id == "appr_seed_1" => Some((*status, decided_by.clone())),
        _ => None,
    });
    assert_eq!(
        approved_card,
        Some((ApprovalStatus::Approved, Some("u_kamal".to_string())))
    );

    // Broadcast channel received events
    let mut saw_message_created = false;
    while let Ok(env) = rx.try_recv() {
        if matches!(env.event, SyncEvent::MessageCreated { .. }) {
            saw_message_created = true;
        }
    }
    assert!(saw_message_created);
}

#[tokio::test]
async fn local_attachment_caching_ui_profile_and_multi_workspace_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let core = TautCore::open(dir.path().to_path_buf()).unwrap();
    core.seed_demo_workspace().unwrap();

    // Local attachment caching with SHA-256
    let payload = b"taut-binary-attachment-payload";
    let att = core
        .upload_attachment(
            DEMO_WORKSPACE_ID,
            "ch_eng",
            "diagram final.png",
            "image/png",
            payload,
        )
        .await
        .unwrap();
    assert_eq!(att.size_bytes, payload.len() as u64);
    assert_eq!(att.sha256.len(), 64);
    let cached_path = dir
        .path()
        .join("attachments")
        .join(DEMO_WORKSPACE_ID)
        .join(format!("{}_diagram_final.png", att.sha256));
    assert!(cached_path.exists());
    assert_eq!(std::fs::read(&cached_path).unwrap(), payload);

    // UI profile persistence across reopen
    let mut tokens = BTreeMap::new();
    tokens.insert("--taut-accent".into(), "#f97316".into());
    let layout = LayoutNode::Split {
        direction: SplitDirection::Horizontal,
        ratio: 0.65,
        first: Box::new(LayoutNode::Pane {
            id: "main".into(),
            kind: "messages".into(),
        }),
        second: Box::new(LayoutNode::Pane {
            id: "thread".into(),
            kind: "thread".into(),
        }),
    };
    let saved = core
        .save_ui_profile(
            DEMO_WORKSPACE_ID,
            UpdateUiProfileRequest {
                theme_name: "solar-ember".into(),
                theme_tokens: tokens.clone(),
                custom_css: ".pane { border-radius: 8px; }".into(),
                sidebar_width: 280,
                thread_width: 420,
                layout_tree: Some(layout.clone()),
            },
        )
        .await
        .unwrap();
    assert_eq!(saved.theme_name, "solar-ember");

    // Reopen database from disk and verify persistence
    drop(core);
    let reopened = TautCore::open(dir.path().to_path_buf()).unwrap();
    let loaded_profile = reopened.get_ui_profile(DEMO_WORKSPACE_ID).unwrap();
    assert_eq!(loaded_profile.theme_name, "solar-ember");
    assert_eq!(loaded_profile.theme_tokens, tokens);
    assert_eq!(loaded_profile.sidebar_width, 280);
    assert_eq!(loaded_profile.thread_width, 420);
    assert_eq!(loaded_profile.layout_tree, Some(layout));

    // Multi-workspace isolation: ws2 search cannot see ws1 messages, and ws2 profile is untouched
    let ws2_profile = reopened.get_ui_profile(DEMO_SECOND_WORKSPACE_ID).unwrap();
    assert_eq!(ws2_profile.theme_name, "taut-emerald");

    reopened
        .send_message(
            DEMO_WORKSPACE_ID,
            SendMessageRequest {
                channel_id: "ch_general".into(),
                thread_root_id: None,
                client_nonce: None,
                blocks: md("secret_ws1_only_token"),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        reopened
            .search_messages(DEMO_WORKSPACE_ID, "secret_ws1_only_token", None, 10)
            .unwrap()
            .len(),
        1
    );
    assert!(
        reopened
            .search_messages(DEMO_SECOND_WORKSPACE_ID, "secret_ws1_only_token", None, 10)
            .unwrap()
            .is_empty()
    );

    // Record agent run & apply_sync_envelope
    let run = AgentRun {
        id: new_id(),
        workspace_id: DEMO_WORKSPACE_ID.into(),
        agent_id: "a_codex".into(),
        channel_id: "ch_agents".into(),
        thread_root_id: None,
        triggered_by: "u_kamal".into(),
        execution_mode: AgentExecutionMode::LocalPaired,
        harness: AgentHarnessKind::Codex,
        status: AgentRunStatus::Running,
        harness_session_ref: Some("acp://codex/42".into()),
        prompt: "Verify WAL checkpoint".into(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
    };
    reopened.record_agent_run(run.clone()).unwrap();
    assert!(
        reopened
            .list_agent_runs(DEMO_WORKSPACE_ID)
            .unwrap()
            .iter()
            .any(|r| r.id == run.id)
    );

    // Safe FTS5 escaping for hostile queries (operators, quotes, hyphens, colons)
    for hostile in [
        "NOT OR AND NEAR",
        "\"unterminated quote",
        "foo:bar-baz (test)",
        "--- !!! ???",
        "   ",
    ] {
        let res = reopened.search_messages(DEMO_WORKSPACE_ID, hostile, None, 10);
        assert!(res.is_ok(), "FTS5 query failed for input {hostile:?}: {res:?}");
    }

    // apply_sync_envelope persists remote messages and advances cursor
    let env_msg = Message {
        id: new_id(),
        workspace_id: DEMO_WORKSPACE_ID.into(),
        channel_id: "ch_general".into(),
        thread_root_id: None,
        author_id: "u_maya".into(),
        seq: 9001,
        client_nonce: None,
        blocks: md("synced_via_envelope_9001"),
        reactions: vec![],
        reply_count: 0,
        latest_reply_at: None,
        edited_at: None,
        created_at: Utc::now(),
    };
    reopened
        .apply_sync_envelope(SyncEnvelope {
            seq: 9001,
            workspace_id: DEMO_WORKSPACE_ID.into(),
            timestamp: Utc::now(),
            event: SyncEvent::MessageCreated { message: env_msg },
        })
        .unwrap();
    assert_eq!(
        reopened
            .search_messages(DEMO_WORKSPACE_ID, "synced_via_envelope_9001", None, 10)
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn bench_fts5_search_and_channel_switch() {
    let dir = tempfile::tempdir().unwrap();
    let core = TautCore::open(dir.path().to_path_buf()).unwrap();
    core.seed_demo_workspace().unwrap();
    let ws = DEMO_WORKSPACE_ID;

    // Create 10 channels and bulk-insert 10,000 messages across them (1,000 per channel)
    let mut channel_ids = Vec::with_capacity(10);
    for i in 0..10 {
        let ch = core
            .create_channel(CreateChannelRequest {
                workspace_id: ws.into(),
                parent_id: Some("ch_eng".into()),
                name: format!("bench-ch-{i}"),
                slug: None,
                topic: None,
                is_private: false,
                inherit_parent_acl: true,
                is_dm: false,
            })
            .await
            .unwrap();
        channel_ids.push(ch.id);
    }

    // Insert 10,000 messages directly in a single SQLite transaction for fast test setup,
    // exercising the exact same schema + FTS5 index used by TautCore.
    let db_path = dir.path().join("taut.db");
    {
        let mut conn = rusqlite::Connection::open(&db_path).unwrap();
        let tx = conn.transaction().unwrap();
        let now = Utc::now().to_rfc3339();
        let mut msg_stmt = tx
            .prepare(
                r#"
                INSERT INTO messages (
                    id, workspace_id, channel_id, thread_root_id, author_id, seq,
                    client_nonce, blocks_json, reply_count, latest_reply_at, edited_at, deleted_at, created_at
                ) VALUES (?1, ?2, ?3, NULL, 'u_kamal', ?4, NULL, ?5, 0, NULL, NULL, NULL, ?6)
                "#,
            )
            .unwrap();
        let mut fts_stmt = tx
            .prepare(
                r#"
                INSERT INTO messages_fts (message_id, workspace_id, channel_id, content)
                VALUES (?1, ?2, ?3, ?4)
                "#,
            )
            .unwrap();

        for i in 0..10_000usize {
            let cid = &channel_ids[i % channel_ids.len()];
            let mid = format!("bench_msg_{i:05}");
            let text = if i % 500 == 0 {
                format!(
                    "Performance checkpoint #{i}: hyperion_latency_needle sqlite fts5 cursor sync benchmark"
                )
            } else {
                format!(
                    "Routine engineering update #{i} discussing rust async runtime channel routing and caching"
                )
            };
            let blocks_json =
                serde_json::to_string(&vec![MessageBlock::Markdown { text: text.clone() }])
                    .unwrap();
            let seq = (1000 + i) as i64;
            msg_stmt
                .execute(rusqlite::params![mid, ws, cid, seq, blocks_json, now])
                .unwrap();
            fts_stmt
                .execute(rusqlite::params![mid, ws, cid, text])
                .unwrap();
        }
        drop(msg_stmt);
        drop(fts_stmt);
        tx.commit().unwrap();
    }

    // Warm up SQLite page cache once, then measure FTS5 search
    let _ = core
        .search_messages(ws, "hyperion_latency_needle", None, 25)
        .unwrap();

    let search_start = Instant::now();
    let hits = core
        .search_messages(ws, "hyperion_latency_needle", None, 25)
        .unwrap();
    let search_elapsed = search_start.elapsed();

    assert_eq!(hits.len(), 20);
    assert!(hits[0].snippet.contains("<b>"));

    // Measure channel switch (loading 1,000 messages for a target channel)
    let switch_start = Instant::now();
    let channel_msgs = core.list_messages(ws, &channel_ids[3], None).unwrap();
    let switch_elapsed = switch_start.elapsed();

    assert_eq!(channel_msgs.len(), 1_000);

    println!(
        "[bench_fts5_search_and_channel_switch] 10,000 msgs | FTS5 search: {:.2} ms ({} hits) | Channel switch (1,000 msgs): {:.2} ms",
        search_elapsed.as_secs_f64() * 1000.0,
        hits.len(),
        switch_elapsed.as_secs_f64() * 1000.0,
    );

    assert!(
        search_elapsed.as_millis() < 50,
        "FTS5 search exceeded 50 ms budget: {:?}",
        search_elapsed
    );
    assert!(
        switch_elapsed.as_millis() < 100,
        "Channel switch exceeded 100 ms budget: {:?}",
        switch_elapsed
    );
}
