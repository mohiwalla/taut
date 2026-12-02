use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::Utc;
use serde::Deserialize;
use taut_agent::{AgentError, LocalAgentDaemon};
use taut_core::{TautCore, WorkspaceSnapshot};
use taut_protocol::{
    AgentConfig, AgentRun, AgentRunId, ApprovalDecisionRequest, AttachmentRecord, Channel,
    ChannelDeleteStrategy, ChannelId, CreateChannelRequest, LayoutNode, Message, MessageBlock,
    MessageId, PrincipalId, SearchHit, SendMessageRequest, StartAgentRunRequest, UiProfile,
    UpdateUiProfileRequest, Workspace, WorkspaceId, new_id,
};
use tracing::warn;

const DEFAULT_SEARCH_LIMIT: usize = 50;

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectWorkspaceInput {
    pub server_url: String,
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub workspace_name: Option<String>,
    #[serde(default)]
    pub register: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendMessageInput {
    pub workspace_id: WorkspaceId,
    pub channel_id: ChannelId,
    #[serde(default)]
    pub thread_root_id: Option<MessageId>,
    pub blocks: Vec<MessageBlock>,
    #[serde(default)]
    pub client_nonce: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StartAgentRunInput {
    pub workspace_id: WorkspaceId,
    pub agent_id: PrincipalId,
    pub channel_id: ChannelId,
    #[serde(default)]
    pub thread_root_id: Option<MessageId>,
    pub prompt: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApprovalDecisionInput {
    pub workspace_id: WorkspaceId,
    pub run_id: AgentRunId,
    pub approval_id: String,
    pub approved: bool,
    #[serde(default)]
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateUiProfileInput {
    pub workspace_id: WorkspaceId,
    pub theme_name: String,
    #[serde(default)]
    pub theme_tokens: BTreeMap<String, String>,
    #[serde(default)]
    pub custom_css: String,
    pub sidebar_width: u32,
    pub thread_width: u32,
    #[serde(default)]
    pub layout_tree: Option<LayoutNode>,
}

/// Shared Tauri managed backend state combining local-first SQLite/FTS5 (`TautCore`)
/// and the local-paired agent runtime (`LocalAgentDaemon`).
#[derive(Clone)]
pub struct AppState {
    pub core: TautCore,
    pub daemon: LocalAgentDaemon,
}

impl AppState {
    /// Initializes `TautCore` (opening `data_dir` when provided, falling back to in-memory),
    /// seeds demo workspaces when empty, and registers all workspace `AgentConfig`s into
    /// `LocalAgentDaemon`.
    pub fn initialize(data_dir: Option<PathBuf>) -> Result<Self, String> {
        let core = match data_dir {
            Some(dir) => match TautCore::open(dir.clone()) {
                Ok(core) => core,
                Err(err) => {
                    warn!(
                        path = %dir.display(),
                        error = %err,
                        "failed to open persistent TautCore database; falling back to in-memory"
                    );
                    TautCore::open_in_memory().map_err(|e| e.to_string())?
                }
            },
            None => TautCore::open_in_memory().map_err(|e| e.to_string())?,
        };

        let workspaces = core.list_workspaces().map_err(|e| e.to_string())?;
        if workspaces.is_empty() {
            core.seed_demo_workspace().map_err(|e| e.to_string())?;
        }

        let daemon = LocalAgentDaemon::new();
        daemon.set_working_dir(std::env::current_dir().ok());

        let state = Self { core, daemon };
        state.sync_all_agent_configs()?;
        Ok(state)
    }

    /// Registers all `AgentConfig` entries from every local workspace into `LocalAgentDaemon`.
    pub fn sync_all_agent_configs(&self) -> Result<(), String> {
        let workspaces = self.core.list_workspaces().map_err(|e| e.to_string())?;
        for ws in workspaces {
            if let Ok(snapshot) = self.core.get_workspace_snapshot(&ws.id) {
                self.register_agent_configs(&snapshot.agent_configs);
            }
        }
        Ok(())
    }

    pub fn register_agent_configs(&self, configs: &[AgentConfig]) {
        for cfg in configs {
            self.daemon.register_config(cfg.clone());
        }
    }

    pub fn list_workspaces(&self) -> Result<Vec<Workspace>, String> {
        self.core.list_workspaces().map_err(|e| e.to_string())
    }

    pub async fn connect_workspace(
        &self,
        input: ConnectWorkspaceInput,
    ) -> Result<WorkspaceSnapshot, String> {
        let snapshot = self
            .core
            .connect_workspace(
                input.server_url,
                input.email,
                input.password,
                input.display_name,
                input.workspace_name,
                input.register,
            )
            .await
            .map_err(|e| e.to_string())?;
        self.register_agent_configs(&snapshot.agent_configs);
        Ok(snapshot)
    }

    pub fn get_workspace_snapshot(&self, workspace_id: &str) -> Result<WorkspaceSnapshot, String> {
        let snapshot = self
            .core
            .get_workspace_snapshot(workspace_id)
            .map_err(|e| e.to_string())?;
        self.register_agent_configs(&snapshot.agent_configs);
        Ok(snapshot)
    }

    pub fn list_channels(&self, workspace_id: &str) -> Result<Vec<Channel>, String> {
        self.core
            .list_channels(workspace_id)
            .map_err(|e| e.to_string())
    }

    pub async fn create_channel(&self, input: CreateChannelRequest) -> Result<Channel, String> {
        self.core
            .create_channel(input)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn move_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        new_parent_id: Option<String>,
    ) -> Result<Channel, String> {
        self.core
            .move_channel(workspace_id, channel_id, new_parent_id)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn delete_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        strategy: ChannelDeleteStrategy,
    ) -> Result<(), String> {
        self.core
            .delete_channel(workspace_id, channel_id, strategy)
            .await
            .map_err(|e| e.to_string())
    }

    pub fn list_messages(
        &self,
        workspace_id: &str,
        channel_id: &str,
        thread_root_id: Option<&str>,
    ) -> Result<Vec<Message>, String> {
        self.core
            .list_messages(workspace_id, channel_id, thread_root_id)
            .map_err(|e| e.to_string())
    }

    pub async fn send_message(&self, input: SendMessageInput) -> Result<Message, String> {
        let workspace_id = input.workspace_id.clone();
        let req = SendMessageRequest {
            channel_id: input.channel_id.clone(),
            thread_root_id: input.thread_root_id.clone(),
            client_nonce: input.client_nonce,
            blocks: input.blocks,
        };

        let message = self
            .core
            .send_message(&workspace_id, req)
            .await
            .map_err(|e| e.to_string())?;

        self.trigger_mentioned_agents(&message);
        Ok(message)
    }

    pub async fn edit_message(
        &self,
        workspace_id: &str,
        message_id: &str,
        blocks: Vec<MessageBlock>,
    ) -> Result<Message, String> {
        self.core
            .edit_message(workspace_id, message_id, blocks)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn delete_message(&self, workspace_id: &str, message_id: &str) -> Result<(), String> {
        self.core
            .delete_message(workspace_id, message_id)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn toggle_reaction(
        &self,
        workspace_id: &str,
        message_id: &str,
        emoji: &str,
    ) -> Result<Message, String> {
        self.core
            .toggle_reaction(workspace_id, message_id, emoji)
            .await
            .map_err(|e| e.to_string())
    }

    pub fn search_messages(
        &self,
        workspace_id: &str,
        query: &str,
        channel_id: Option<&str>,
    ) -> Result<Vec<SearchHit>, String> {
        self.core
            .search_messages(workspace_id, query, channel_id, DEFAULT_SEARCH_LIMIT)
            .map_err(|e| e.to_string())
    }

    pub async fn upload_attachment(
        &self,
        workspace_id: &str,
        channel_id: &str,
        filename: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<AttachmentRecord, String> {
        self.core
            .upload_attachment(workspace_id, channel_id, filename, mime_type, bytes)
            .await
            .map_err(|e| e.to_string())
    }

    /// Executes an agent run via `LocalAgentDaemon::start_run`, records the `AgentRun` in
    /// `TautCore`, and persists any returned `MessageBlock`s via `TautCore::insert_remote_message`
    /// so they broadcast live over `"taut://sync"`.
    pub async fn start_agent_run(&self, input: StartAgentRunInput) -> Result<AgentRun, String> {
        let snapshot = self
            .core
            .get_workspace_snapshot(&input.workspace_id)
            .map_err(|e| e.to_string())?;
        let triggered_by = snapshot.current_principal.id.clone();

        // Use an existing daemon config if registered (preserving runtime overrides), otherwise
        // seed it from the workspace snapshot's agent configs.
        let daemon_has_config = self
            .daemon
            .list_configs()
            .iter()
            .any(|cfg| cfg.principal_id == input.agent_id);
        let fallback_config = if daemon_has_config {
            None
        } else {
            let found = snapshot
                .agent_configs
                .iter()
                .find(|cfg| cfg.principal_id == input.agent_id)
                .cloned();
            if let Some(ref cfg) = found {
                self.daemon.register_config(cfg.clone());
            }
            found
        };

        let context_messages = self
            .core
            .list_messages(
                &input.workspace_id,
                &input.channel_id,
                input.thread_root_id.as_deref(),
            )
            .unwrap_or_default();

        let next_seq = self.next_message_seq(
            &input.workspace_id,
            &input.channel_id,
            &context_messages,
        );

        let req = StartAgentRunRequest {
            agent_id: input.agent_id,
            channel_id: input.channel_id,
            thread_root_id: input.thread_root_id,
            prompt: input.prompt,
        };

        let (run, output) = self
            .daemon
            .start_run(
                req,
                input.workspace_id,
                triggered_by,
                fallback_config,
                context_messages,
            )
            .await
            .map_err(|e| e.to_string())?;

        self.core
            .record_agent_run(run.clone())
            .map_err(|e| e.to_string())?;

        if !output.blocks.is_empty() {
            let agent_message = Message {
                id: new_id(),
                workspace_id: run.workspace_id.clone(),
                channel_id: run.channel_id.clone(),
                thread_root_id: run.thread_root_id.clone(),
                author_id: run.agent_id.clone(),
                seq: next_seq,
                client_nonce: None,
                blocks: output.blocks,
                reactions: Vec::new(),
                reply_count: 0,
                latest_reply_at: None,
                edited_at: None,
                created_at: Utc::now(),
            };
            self.core
                .insert_remote_message(agent_message)
                .map_err(|e| e.to_string())?;
        }

        Ok(run)
    }

    /// Applies an approval decision in both `LocalAgentDaemon` and `TautCore`, and syncs any
    /// resulting `AgentRun` status transition back into `TautCore`.
    pub async fn decide_approval(
        &self,
        input: ApprovalDecisionInput,
    ) -> Result<Option<Message>, String> {
        let req = ApprovalDecisionRequest {
            run_id: input.run_id.clone(),
            approval_id: input.approval_id,
            approved: input.approved,
            comment: input.comment,
        };

        match self.daemon.decide_approval(&req) {
            Ok(_) => {}
            Err(AgentError::RunNotFound(_)) => {
                // Historical, seeded, or remote runs are persisted in TautCore even when not in
                // the current LocalAgentDaemon memory map.
            }
            Err(err) => return Err(err.to_string()),
        }

        let updated_msg = self
            .core
            .decide_approval(&input.workspace_id, req)
            .await
            .map_err(|e| e.to_string())?;

        if let Some(updated_run) = self.daemon.get_run(&input.run_id)
            && let Err(err) = self.core.record_agent_run(updated_run)
        {
            warn!(
                workspace_id = %input.workspace_id,
                run_id = %input.run_id,
                error = %err,
                "failed to record updated agent run status after approval decision"
            );
        }

        Ok(updated_msg)
    }

    pub fn get_ui_profile(&self, workspace_id: &str) -> Result<UiProfile, String> {
        self.core
            .get_ui_profile(workspace_id)
            .map_err(|e| e.to_string())
    }

    pub async fn save_ui_profile(&self, input: UpdateUiProfileInput) -> Result<UiProfile, String> {
        let req = UpdateUiProfileRequest {
            theme_name: input.theme_name,
            theme_tokens: input.theme_tokens,
            custom_css: input.custom_css,
            sidebar_width: input.sidebar_width,
            thread_width: input.thread_width,
            layout_tree: input.layout_tree,
        };
        self.core
            .save_ui_profile(&input.workspace_id, req)
            .await
            .map_err(|e| e.to_string())
    }

    fn trigger_mentioned_agents(&self, message: &Message) {
        let markdown_text = extract_markdown_text(&message.blocks);
        if markdown_text.is_empty() {
            return;
        }

        let Ok(snapshot) = self.core.get_workspace_snapshot(&message.workspace_id) else {
            return;
        };

        let mentioned_agents =
            LocalAgentDaemon::detect_mentions(&markdown_text, &snapshot.principals);
        if mentioned_agents.is_empty() {
            return;
        }

        for agent_id in mentioned_agents {
            let state = self.clone();
            let handle = snapshot
                .principals
                .iter()
                .find(|p| p.id == agent_id)
                .map(|p| p.handle.as_str())
                .unwrap_or("");
            let cleaned_prompt = if !handle.is_empty() {
                let tag = format!("@{handle}");
                let stripped = markdown_text.replace(&tag, "").trim().to_string();
                if stripped.is_empty() {
                    markdown_text.clone()
                } else {
                    stripped
                }
            } else {
                markdown_text.clone()
            };
            let input = StartAgentRunInput {
                workspace_id: message.workspace_id.clone(),
                agent_id,
                channel_id: message.channel_id.clone(),
                thread_root_id: message.thread_root_id.clone(),
                prompt: cleaned_prompt,
            };
            tokio::spawn(async move {
                if let Err(err) = state.start_agent_run(input).await {
                    warn!(error = %err, "mention-triggered local agent run failed");
                }
            });
        }
    }

    fn next_message_seq(
        &self,
        workspace_id: &str,
        channel_id: &str,
        context_messages: &[Message],
    ) -> i64 {
        let ctx_max = context_messages.iter().map(|m| m.seq).max().unwrap_or(0);
        let channel_max = self
            .core
            .list_messages(workspace_id, channel_id, None)
            .ok()
            .and_then(|msgs| msgs.iter().map(|m| m.seq).max())
            .unwrap_or(0);
        ctx_max.max(channel_max) + 1
    }
}

fn extract_markdown_text(blocks: &[MessageBlock]) -> String {
    blocks
        .iter()
        .filter_map(|block| match block {
            MessageBlock::Markdown { text } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}
