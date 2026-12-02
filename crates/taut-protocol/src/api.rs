use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::domain::*;
use crate::ids::*;
use crate::ws::SyncEnvelope;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    pub display_name: String,
    pub handle: Option<String>,
    pub workspace_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MagicLinkRequest {
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MagicLinkIssuedResponse {
    pub sent: bool,
    /// Populated only in local dev / test mode for passwordless testing.
    pub dev_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MagicLinkVerifyRequest {
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcStartResponse {
    pub provider: String,
    pub authorize_url: String,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuthProviderInfo {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub configured: bool,
    pub start_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    pub token: String,
    pub principal: Principal,
    pub workspace: Workspace,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateChannelRequest {
    pub workspace_id: WorkspaceId,
    pub parent_id: Option<ChannelId>,
    pub name: String,
    pub slug: Option<String>,
    pub topic: Option<String>,
    #[serde(default)]
    pub is_private: bool,
    #[serde(default = "default_true")]
    pub inherit_parent_acl: bool,
    #[serde(default)]
    pub is_dm: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoveChannelRequest {
    pub new_parent_id: Option<ChannelId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteChannelRequest {
    pub strategy: ChannelDeleteStrategy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessageRequest {
    pub channel_id: ChannelId,
    pub thread_root_id: Option<MessageId>,
    pub client_nonce: Option<String>,
    pub blocks: Vec<MessageBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditMessageRequest {
    pub blocks: Vec<MessageBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToggleReactionRequest {
    pub emoji: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ListMessagesQuery {
    pub thread_root_id: Option<MessageId>,
    pub before_seq: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SearchQuery {
    pub q: String,
    pub channel_id: Option<ChannelId>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterAgentRequest {
    pub workspace_id: WorkspaceId,
    pub handle: String,
    pub display_name: String,
    pub execution_mode: AgentExecutionMode,
    pub harness: AgentHarnessKind,
    pub model: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub endpoint_url: Option<String>,
    pub command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartAgentRunRequest {
    pub agent_id: PrincipalId,
    pub channel_id: ChannelId,
    pub thread_root_id: Option<MessageId>,
    pub prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalDecisionRequest {
    pub run_id: AgentRunId,
    pub approval_id: String,
    pub approved: bool,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateUiProfileRequest {
    pub theme_name: String,
    #[serde(default)]
    pub theme_tokens: BTreeMap<String, String>,
    #[serde(default)]
    pub custom_css: String,
    pub sidebar_width: u32,
    pub thread_width: u32,
    pub layout_tree: Option<LayoutNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncPullQuery {
    pub after_seq: Option<i64>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPullResponse {
    pub latest_seq: i64,
    pub events: Vec<SyncEnvelope>,
    pub workspaces: Vec<Workspace>,
    pub principals: Vec<Principal>,
    pub channels: Vec<Channel>,
    pub messages: Vec<Message>,
    pub agent_configs: Vec<AgentConfig>,
    pub ui_profile: Option<UiProfile>,
}
