pub mod commands;
pub mod state;

use std::path::PathBuf;

use tauri::{Emitter, Manager};
use tokio::sync::broadcast::error::RecvError;
use tracing::warn;

use crate::state::AppState;

pub const SYNC_EVENT_NAME: &str = "taut://sync";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();

    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app
                .path()
                .app_local_data_dir()
                .unwrap_or_else(|_| PathBuf::from("./.taut-data"));

            let state = AppState::initialize(Some(data_dir))
                .map_err(|err| std::io::Error::other(err))?;

            app.manage(state.clone());

            let app_handle = app.handle().clone();
            let mut rx = state.core.subscribe();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(envelope) => {
                            if let Err(err) = app_handle.emit(SYNC_EVENT_NAME, envelope) {
                                warn!(error = %err, "failed to emit taut://sync event");
                            }
                        }
                        Err(RecvError::Lagged(skipped)) => {
                            warn!(skipped, "sync broadcast receiver lagged");
                        }
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(target_os = "macos")]
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (window, event);
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_workspaces,
            commands::connect_workspace,
            commands::get_workspace_snapshot,
            commands::list_channels,
            commands::create_channel,
            commands::move_channel,
            commands::delete_channel,
            commands::list_messages,
            commands::send_message,
            commands::edit_message,
            commands::delete_message,
            commands::toggle_reaction,
            commands::search_messages,
            commands::upload_attachment,
            commands::start_agent_run,
            commands::decide_approval,
            commands::get_ui_profile,
            commands::save_ui_profile,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Taut desktop application")
        .run(|app_handle, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } = event
                && let Some(window) = app_handle.get_webview_window("main")
            {
                let _ = window.show();
                let _ = window.set_focus();
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app_handle, event);
        });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use taut_core::DEMO_WORKSPACE_ID;
    use taut_protocol::{
        AgentConfig, AgentExecutionMode, AgentHarnessKind, AgentRunStatus, ApprovalStatus,
        ChannelDeleteStrategy, CreateChannelRequest, MessageBlock, SyncEvent,
    };

    use crate::state::{
        AppState, ApprovalDecisionInput, SendMessageInput, StartAgentRunInput,
        UpdateUiProfileInput,
    };

    #[tokio::test]
    async fn app_state_initializes_seeds_demo_and_completes_agent_approval_roundtrip() {
        let state = AppState::initialize(None).expect("AppState initializes in-memory");

        // 1. Demo workspaces seeded and agent configs registered in LocalAgentDaemon.
        let workspaces = state.list_workspaces().expect("list workspaces");
        assert!(
            workspaces.iter().any(|w| w.id == DEMO_WORKSPACE_ID),
            "demo workspace should be seeded"
        );
        let snapshot = state
            .get_workspace_snapshot(DEMO_WORKSPACE_ID)
            .expect("get demo snapshot");
        assert!(!snapshot.agent_configs.is_empty());

        let registered = state.daemon.list_configs();
        for cfg in &snapshot.agent_configs {
            assert!(
                registered.iter().any(|c| c.principal_id == cfg.principal_id),
                "seeded agent {} should be registered in LocalAgentDaemon",
                cfg.principal_id
            );
        }

        // Override `a_t3code` command to None so test stays 100% deterministic even if a local
        // binary named `t3code` exists on PATH.
        state.daemon.register_config(AgentConfig {
            principal_id: "a_t3code".to_string(),
            workspace_id: DEMO_WORKSPACE_ID.to_string(),
            owner_principal_id: snapshot.current_principal.id.clone(),
            execution_mode: AgentExecutionMode::LocalPaired,
            harness: AgentHarnessKind::T3Code,
            model: Some("claude-sonnet-4".to_string()),
            capabilities: vec!["ui_customize".to_string()],
            endpoint_url: None,
            command: None,
        });

        let mut sync_rx = state.core.subscribe();

        // 2. Start agent run via AppState (LocalAgentDaemon + TautCore persistence).
        let run = state
            .start_agent_run(StartAgentRunInput {
                workspace_id: DEMO_WORKSPACE_ID.to_string(),
                agent_id: "a_t3code".to_string(),
                channel_id: "ch_eng".to_string(),
                thread_root_id: None,
                prompt: "Switch to a compact dark theme".to_string(),
            })
            .await
            .expect("start_agent_run succeeds");

        assert_eq!(run.status, AgentRunStatus::WaitingApproval);

        // Verify the agent run was recorded in TautCore.
        let runs = state
            .core
            .list_agent_runs(DEMO_WORKSPACE_ID)
            .expect("list agent runs");
        assert!(runs.iter().any(|r| r.id == run.id));

        // Verify the agent's message (with ApprovalCard) was persisted into TautCore.
        let messages = state
            .list_messages(DEMO_WORKSPACE_ID, "ch_eng", None)
            .expect("list messages");
        let (agent_msg_id, approval_id) = messages
            .iter()
            .find_map(|msg| {
                if msg.author_id != "a_t3code" {
                    return None;
                }
                msg.blocks.iter().find_map(|b| match b {
                    MessageBlock::ApprovalCard {
                        run_id,
                        approval_id,
                        status: ApprovalStatus::Pending,
                        ..
                    } if run_id == &run.id => Some((msg.id.clone(), approval_id.clone())),
                    _ => None,
                })
            })
            .expect("persisted agent message should contain a pending ApprovalCard");

        // Verify SyncEnvelopes were emitted for both AgentRunUpdated and MessageCreated.
        let mut saw_run_event = false;
        let mut saw_msg_event = false;
        while let Ok(env) = sync_rx.try_recv() {
            match env.event {
                SyncEvent::AgentRunUpdated { run: r } if r.id == run.id => saw_run_event = true,
                SyncEvent::MessageCreated { message: m } if m.id == agent_msg_id => {
                    saw_msg_event = true;
                }
                _ => {}
            }
        }
        assert!(saw_run_event, "expected AgentRunUpdated sync envelope");
        assert!(saw_msg_event, "expected MessageCreated sync envelope");

        // 3. Decide approval and verify both LocalAgentDaemon and TautCore updated.
        let updated_msg = state
            .decide_approval(ApprovalDecisionInput {
                workspace_id: DEMO_WORKSPACE_ID.to_string(),
                run_id: run.id.clone(),
                approval_id: approval_id.clone(),
                approved: true,
                comment: Some("Ship it".to_string()),
            })
            .await
            .expect("decide_approval succeeds")
            .expect("matching approval card message should be returned");

        assert_eq!(updated_msg.id, agent_msg_id);
        assert!(updated_msg.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::ApprovalCard {
                approval_id: id,
                status: ApprovalStatus::Approved,
                decided_by: Some(_),
                decided_at: Some(_),
                ..
            } if id == &approval_id
        )));

        let daemon_run = state
            .daemon
            .get_run(&run.id)
            .expect("run tracked in LocalAgentDaemon");
        assert_eq!(daemon_run.status, AgentRunStatus::Completed);

        let core_runs = state
            .core
            .list_agent_runs(DEMO_WORKSPACE_ID)
            .expect("list core runs");
        let core_run = core_runs
            .iter()
            .find(|r| r.id == run.id)
            .expect("run persisted in TautCore");
        assert_eq!(core_run.status, AgentRunStatus::Completed);

        // 4. Verify seeded historical approval card (not in daemon memory) can still be decided.
        let seeded_updated = state
            .decide_approval(ApprovalDecisionInput {
                workspace_id: DEMO_WORKSPACE_ID.to_string(),
                run_id: "run_seed_1".to_string(),
                approval_id: "appr_seed_1".to_string(),
                approved: true,
                comment: None,
            })
            .await
            .expect("seeded approval decision succeeds")
            .expect("seeded message updated");
        assert!(seeded_updated.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::ApprovalCard {
                approval_id,
                status: ApprovalStatus::Approved,
                ..
            } if approval_id == "appr_seed_1"
        )));
    }

    #[tokio::test]
    async fn send_message_mentions_trigger_local_agent_and_core_crud_works() {
        let state = AppState::initialize(None).expect("AppState initializes");
        let snapshot = state
            .get_workspace_snapshot(DEMO_WORKSPACE_ID)
            .expect("snapshot");

        // Ensure deterministic local execution for `@t3code`.
        state.daemon.register_config(AgentConfig {
            principal_id: "a_t3code".to_string(),
            workspace_id: DEMO_WORKSPACE_ID.to_string(),
            owner_principal_id: snapshot.current_principal.id,
            execution_mode: AgentExecutionMode::LocalPaired,
            harness: AgentHarnessKind::T3Code,
            model: None,
            capabilities: vec!["ui_customize".to_string()],
            endpoint_url: None,
            command: None,
        });

        let mut sync_rx = state.core.subscribe();

        // Create, move, and use a new channel.
        let ch = state
            .create_channel(CreateChannelRequest {
                workspace_id: DEMO_WORKSPACE_ID.to_string(),
                parent_id: Some("ch_eng".to_string()),
                name: "desktop".to_string(),
                slug: None,
                topic: Some("Tauri v2 backend".to_string()),
                is_private: false,
                inherit_parent_acl: true,
                is_dm: false,
            })
            .await
            .expect("create_channel");

        let moved = state
            .move_channel(DEMO_WORKSPACE_ID, &ch.id, None)
            .await
            .expect("move_channel");
        assert_eq!(moved.parent_id, None);

        // Sending a message mentioning `@t3code` should auto-spawn a local agent run.
        let sent = state
            .send_message(SendMessageInput {
                workspace_id: DEMO_WORKSPACE_ID.to_string(),
                channel_id: ch.id.clone(),
                thread_root_id: None,
                blocks: vec![MessageBlock::Markdown {
                    text: "Hey @t3code please switch to a light theme".to_string(),
                }],
                client_nonce: None,
            })
            .await
            .expect("send_message");

        // Wait briefly for the spawned mention-triggered agent run to emit its message.
        let agent_msg = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if let Ok(env) = sync_rx.recv().await
                    && let SyncEvent::MessageCreated { message } = env.event
                    && message.channel_id == ch.id
                    && message.author_id == "a_t3code"
                {
                    return message;
                }
            }
        })
        .await
        .expect("mention-triggered agent should post a reply");
        assert!(!agent_msg.blocks.is_empty());

        // Search, edit, react, upload attachment, and save UI profile.
        let hits = state
            .search_messages(DEMO_WORKSPACE_ID, "light theme", Some(&ch.id))
            .expect("search_messages");
        assert!(!hits.is_empty());

        let edited = state
            .edit_message(
                DEMO_WORKSPACE_ID,
                &sent.id,
                vec![MessageBlock::Markdown {
                    text: "Updated mention message".to_string(),
                }],
            )
            .await
            .expect("edit_message");
        assert!(edited.edited_at.is_some());

        let reacted = state
            .toggle_reaction(DEMO_WORKSPACE_ID, &sent.id, "🔥")
            .await
            .expect("toggle_reaction");
        assert_eq!(reacted.reactions.len(), 1);

        let attachment = state
            .upload_attachment(
                DEMO_WORKSPACE_ID,
                &ch.id,
                "notes.txt",
                "text/plain",
                b"hello taut",
            )
            .await
            .expect("upload_attachment");
        assert_eq!(attachment.size_bytes, 10);

        let profile = state
            .save_ui_profile(UpdateUiProfileInput {
                workspace_id: DEMO_WORKSPACE_ID.to_string(),
                theme_name: "taut-midnight".to_string(),
                theme_tokens: Default::default(),
                custom_css: String::new(),
                sidebar_width: 240,
                thread_width: 360,
                layout_tree: None,
            })
            .await
            .expect("save_ui_profile");
        assert_eq!(profile.theme_name, "taut-midnight");
        assert_eq!(
            state
                .get_ui_profile(DEMO_WORKSPACE_ID)
                .expect("get_ui_profile")
                .sidebar_width,
            240
        );

        state
            .delete_message(DEMO_WORKSPACE_ID, &sent.id)
            .await
            .expect("delete_message");
        state
            .delete_channel(DEMO_WORKSPACE_ID, &ch.id, ChannelDeleteStrategy::Cascade)
            .await
            .expect("delete_channel");
    }
}
