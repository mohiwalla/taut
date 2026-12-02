use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::ids::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    pub slug: String,
    pub server_url: String,
    pub edit_history_visible: bool,
    pub compliance_mode: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PrincipalKind {
    Human,
    Agent,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PresenceStatus {
    Online,
    Away,
    Busy,
    Offline,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Principal {
    pub id: PrincipalId,
    pub workspace_id: WorkspaceId,
    pub kind: PrincipalKind,
    pub handle: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub status: PresenceStatus,
    pub status_text: Option<String>,
    #[serde(default)]
    pub metadata: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentExecutionMode {
    LocalPaired,
    Remote,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum AgentHarnessKind {
    Acp,
    Codex,
    T3Code,
    ClaudeCode,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentConfig {
    pub principal_id: PrincipalId,
    pub workspace_id: WorkspaceId,
    pub owner_principal_id: PrincipalId,
    pub execution_mode: AgentExecutionMode,
    pub harness: AgentHarnessKind,
    pub model: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub endpoint_url: Option<String>,
    pub command: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChannelRole {
    Owner,
    Admin,
    Member,
    Guest,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Channel {
    pub id: ChannelId,
    pub workspace_id: WorkspaceId,
    pub parent_id: Option<ChannelId>,
    /// Postgres `ltree` path, e.g. `engineering.backend.sync`
    pub path: String,
    pub slug: String,
    pub name: String,
    pub topic: Option<String>,
    pub is_private: bool,
    pub inherit_parent_acl: bool,
    pub is_dm: bool,
    #[serde(default)]
    pub unread_count: u32,
    #[serde(default)]
    pub mention_count: u32,
    pub archived_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChannelMember {
    pub channel_id: ChannelId,
    pub principal_id: PrincipalId,
    pub role: ChannelRole,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChannelDeleteStrategy {
    Cascade,
    ReparentToParent,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Denied,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MessageBlock {
    Markdown {
        text: String,
    },
    CodeDiff {
        file_path: String,
        language: Option<String>,
        unified_diff: String,
        additions: u32,
        deletions: u32,
    },
    AgentToolCall {
        run_id: AgentRunId,
        call_id: String,
        tool_name: String,
        status: ToolCallStatus,
        summary: String,
        #[serde(default)]
        input: serde_json::Value,
        output: Option<serde_json::Value>,
        duration_ms: Option<u64>,
    },
    ApprovalCard {
        run_id: AgentRunId,
        approval_id: String,
        title: String,
        description: String,
        action_kind: String,
        scope: Option<String>,
        status: ApprovalStatus,
        decided_by: Option<PrincipalId>,
        decided_at: Option<DateTime<Utc>>,
    },
    Attachment {
        attachment_id: AttachmentId,
        filename: String,
        mime_type: String,
        size_bytes: u64,
        url: String,
    },
    CanvasEmbed {
        canvas_id: CanvasId,
        title: String,
        preview_text: Option<String>,
    },
    HuddleCard {
        huddle_id: String,
        channel_id: ChannelId,
        active: bool,
        participant_ids: Vec<PrincipalId>,
        recording_url: Option<String>,
    },
    CustomWidget {
        widget_id: WidgetId,
        title: String,
        #[serde(default)]
        props: serde_json::Value,
    },
}

impl MessageBlock {
    /// Extracts searchable plain text from a block for FTS5 indexing.
    pub fn plain_text(&self) -> String {
        match self {
            MessageBlock::Markdown { text } => text.clone(),
            MessageBlock::CodeDiff {
                file_path,
                unified_diff,
                ..
            } => format!("{file_path}\n{unified_diff}"),
            MessageBlock::AgentToolCall {
                tool_name, summary, ..
            } => format!("{tool_name} {summary}"),
            MessageBlock::ApprovalCard {
                title,
                description,
                action_kind,
                ..
            } => format!("{title} {description} {action_kind}"),
            MessageBlock::Attachment { filename, .. } => filename.clone(),
            MessageBlock::CanvasEmbed {
                title,
                preview_text,
                ..
            } => match preview_text {
                Some(p) => format!("{title} {p}"),
                None => title.clone(),
            },
            MessageBlock::HuddleCard { huddle_id, .. } => format!("Huddle {huddle_id}"),
            MessageBlock::CustomWidget { title, .. } => title.clone(),
        }
    }
}

pub fn extract_blocks_plain_text(blocks: &[MessageBlock]) -> String {
    blocks
        .iter()
        .map(MessageBlock::plain_text)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReactionSummary {
    pub emoji: String,
    pub count: u32,
    pub principal_ids: Vec<PrincipalId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Message {
    pub id: MessageId,
    pub workspace_id: WorkspaceId,
    pub channel_id: ChannelId,
    pub thread_root_id: Option<MessageId>,
    pub author_id: PrincipalId,
    pub seq: i64,
    pub client_nonce: Option<String>,
    pub blocks: Vec<MessageBlock>,
    #[serde(default)]
    pub reactions: Vec<ReactionSummary>,
    #[serde(default)]
    pub reply_count: u32,
    pub latest_reply_at: Option<DateTime<Utc>>,
    pub edited_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MessageRevision {
    pub id: RevisionId,
    pub message_id: MessageId,
    pub blocks: Vec<MessageBlock>,
    pub edited_by: PrincipalId,
    pub edited_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttachmentRecord {
    pub id: AttachmentId,
    pub workspace_id: WorkspaceId,
    pub channel_id: ChannelId,
    pub uploaded_by: PrincipalId,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub storage_key: String,
    pub sha256: String,
    pub url: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentRunStatus {
    Queued,
    Running,
    WaitingApproval,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentRun {
    pub id: AgentRunId,
    pub workspace_id: WorkspaceId,
    pub agent_id: PrincipalId,
    pub channel_id: ChannelId,
    pub thread_root_id: Option<MessageId>,
    pub triggered_by: PrincipalId,
    pub execution_mode: AgentExecutionMode,
    pub harness: AgentHarnessKind,
    pub status: AgentRunStatus,
    pub harness_session_ref: Option<String>,
    pub prompt: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentRunEventKind {
    Started,
    TextDelta,
    ToolCall,
    CodeDiff,
    ApprovalRequested,
    ApprovalDecided,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentRunEvent {
    pub id: String,
    pub run_id: AgentRunId,
    pub seq: i64,
    pub kind: AgentRunEventKind,
    #[serde(default)]
    pub payload: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LayoutNode {
    Split {
        direction: SplitDirection,
        ratio: f32,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
    Pane {
        id: String,
        kind: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UiProfile {
    pub principal_id: PrincipalId,
    pub workspace_id: WorkspaceId,
    pub theme_name: String,
    #[serde(default)]
    pub theme_tokens: BTreeMap<String, String>,
    #[serde(default)]
    pub custom_css: String,
    pub sidebar_width: u32,
    pub thread_width: u32,
    pub layout_tree: Option<LayoutNode>,
    pub updated_at: DateTime<Utc>,
}

impl UiProfile {
    pub fn default_for(principal_id: PrincipalId, workspace_id: WorkspaceId) -> Self {
        Self {
            principal_id,
            workspace_id,
            theme_name: "taut-dark".to_string(),
            theme_tokens: BTreeMap::new(),
            custom_css: String::new(),
            sidebar_width: 264,
            thread_width: 380,
            layout_tree: None,
            updated_at: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiWidgetScope {
    Personal,
    Channel,
    Workspace,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UiWidget {
    pub id: WidgetId,
    pub workspace_id: WorkspaceId,
    pub owner_id: PrincipalId,
    pub name: String,
    pub description: String,
    pub source_bundle: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    pub shared_scope: UiWidgetScope,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SearchHit {
    pub message: Message,
    pub channel_name: String,
    pub channel_path: String,
    pub snippet: String,
    pub rank: f64,
}
