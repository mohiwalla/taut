export type WorkspaceId = string;
export type PrincipalId = string;
export type ChannelId = string;
export type MessageId = string;
export type AttachmentId = string;
export type AgentRunId = string;
export type WidgetId = string;
export type CanvasId = string;

export interface Workspace {
  id: WorkspaceId;
  name: string;
  slug: string;
  server_url: string;
  edit_history_visible: boolean;
  compliance_mode: boolean;
  created_at: string;
}

export type PrincipalKind = "human" | "agent";
export type PresenceStatus = "online" | "away" | "busy" | "offline";

export interface Principal {
  id: PrincipalId;
  workspace_id: WorkspaceId;
  kind: PrincipalKind;
  handle: string;
  display_name: string;
  avatar_url: string | null;
  status: PresenceStatus;
  status_text: string | null;
  metadata: Record<string, unknown>;
  created_at: string;
}

export type AgentExecutionMode = "local_paired" | "remote";
export type AgentHarnessKind = "acp" | "codex" | "t3_code" | "claude_code" | "custom";

export interface AgentConfig {
  principal_id: PrincipalId;
  workspace_id: WorkspaceId;
  owner_principal_id: PrincipalId;
  execution_mode: AgentExecutionMode;
  harness: AgentHarnessKind;
  model: string | null;
  capabilities: string[];
  endpoint_url: string | null;
  command: string | null;
}

export type ChannelDeleteStrategy = "cascade" | "reparent_to_parent";

export interface Channel {
  id: ChannelId;
  workspace_id: WorkspaceId;
  parent_id: ChannelId | null;
  path: string;
  slug: string;
  name: string;
  topic: string | null;
  is_private: boolean;
  inherit_parent_acl: boolean;
  is_dm: boolean;
  unread_count: number;
  mention_count: number;
  archived_at: string | null;
  created_at: string;
}

export type ToolCallStatus = "pending" | "running" | "succeeded" | "failed";
export type ApprovalStatus = "pending" | "approved" | "denied" | "expired";

export type MessageBlock =
  | { type: "markdown"; text: string }
  | {
      type: "code_diff";
      file_path: string;
      language: string | null;
      unified_diff: string;
      additions: number;
      deletions: number;
    }
  | {
      type: "agent_tool_call";
      run_id: AgentRunId;
      call_id: string;
      tool_name: string;
      status: ToolCallStatus;
      summary: string;
      input: unknown;
      output: unknown | null;
      duration_ms: number | null;
    }
  | {
      type: "approval_card";
      run_id: AgentRunId;
      approval_id: string;
      title: string;
      description: string;
      action_kind: string;
      scope: string | null;
      status: ApprovalStatus;
      decided_by: PrincipalId | null;
      decided_at: string | null;
    }
  | {
      type: "attachment";
      attachment_id: AttachmentId;
      filename: string;
      mime_type: string;
      size_bytes: number;
      url: string;
    }
  | {
      type: "canvas_embed";
      canvas_id: CanvasId;
      title: string;
      preview_text: string | null;
    }
  | {
      type: "huddle_card";
      huddle_id: string;
      channel_id: ChannelId;
      active: boolean;
      participant_ids: PrincipalId[];
      recording_url: string | null;
    }
  | {
      type: "custom_widget";
      widget_id: WidgetId;
      title: string;
      props: Record<string, unknown>;
    };

export interface ReactionSummary {
  emoji: string;
  count: number;
  principal_ids: PrincipalId[];
}

export interface Message {
  id: MessageId;
  workspace_id: WorkspaceId;
  channel_id: ChannelId;
  thread_root_id: MessageId | null;
  author_id: PrincipalId;
  seq: number;
  client_nonce: string | null;
  blocks: MessageBlock[];
  reactions: ReactionSummary[];
  reply_count: number;
  latest_reply_at: string | null;
  edited_at: string | null;
  created_at: string;
}

export interface AttachmentRecord {
  id: AttachmentId;
  workspace_id: WorkspaceId;
  channel_id: ChannelId;
  uploaded_by: PrincipalId;
  filename: string;
  mime_type: string;
  size_bytes: number;
  storage_key: string;
  sha256: string;
  url: string;
  created_at: string;
}

export type AgentRunStatus =
  | "queued"
  | "running"
  | "waiting_approval"
  | "completed"
  | "failed"
  | "cancelled";

export interface AgentRun {
  id: AgentRunId;
  workspace_id: WorkspaceId;
  agent_id: PrincipalId;
  channel_id: ChannelId;
  thread_root_id: MessageId | null;
  triggered_by: PrincipalId;
  execution_mode: AgentExecutionMode;
  harness: AgentHarnessKind;
  status: AgentRunStatus;
  harness_session_ref: string | null;
  prompt: string;
  created_at: string;
  updated_at: string;
}

export interface LayoutNodeSplit {
  type: "split";
  direction: "horizontal" | "vertical";
  ratio: number;
  first: LayoutNode;
  second: LayoutNode;
}

export interface LayoutNodePane {
  type: "pane";
  id: string;
  kind: string;
}

export type LayoutNode = LayoutNodeSplit | LayoutNodePane;

export interface UiProfile {
  principal_id: PrincipalId;
  workspace_id: WorkspaceId;
  theme_name: string;
  theme_tokens: Record<string, string>;
  custom_css: string;
  sidebar_width: number;
  thread_width: number;
  layout_tree: LayoutNode | null;
  updated_at: string;
}

export interface SearchHit {
  message: Message;
  channel_name: string;
  channel_path: string;
  snippet: string;
  rank: number;
}

export interface AuthResponse {
  token: string;
  principal: Principal;
  workspace: Workspace;
}

export interface WorkspaceSnapshot {
  workspace: Workspace;
  current_principal: Principal;
  principals: Principal[];
  channels: Channel[];
  agent_configs: AgentConfig[];
  ui_profile: UiProfile;
}

export type SyncEvent =
  | { type: "channel_created"; channel: Channel }
  | { type: "channel_updated"; channel: Channel }
  | {
      type: "channel_deleted";
      channel_id: ChannelId;
      strategy: ChannelDeleteStrategy;
      affected_channel_ids: ChannelId[];
    }
  | { type: "message_created"; message: Message }
  | { type: "message_updated"; message: Message }
  | {
      type: "message_deleted";
      message_id: MessageId;
      channel_id: ChannelId;
      thread_root_id: MessageId | null;
      purged: boolean;
    }
  | {
      type: "reaction_updated";
      message_id: MessageId;
      channel_id: ChannelId;
      reactions: ReactionSummary[];
    }
  | { type: "principal_updated"; principal: Principal }
  | { type: "agent_run_updated"; run: AgentRun }
  | { type: "ui_profile_updated"; profile: UiProfile };

export interface SyncEnvelope {
  seq: number;
  workspace_id: WorkspaceId;
  timestamp: string;
  event: SyncEvent;
}

export interface CreateChannelInput {
  workspace_id: WorkspaceId;
  parent_id?: ChannelId | null;
  name: string;
  slug?: string;
  topic?: string;
  is_private?: boolean;
  inherit_parent_acl?: boolean;
  is_dm?: boolean;
}

export interface SendMessageInput {
  workspace_id: WorkspaceId;
  channel_id: ChannelId;
  thread_root_id?: MessageId | null;
  blocks: MessageBlock[];
  client_nonce?: string;
}

export interface ConnectWorkspaceInput {
  server_url: string;
  email: string;
  password: string;
  display_name?: string;
  workspace_name?: string;
  register?: boolean;
}

export interface StartAgentRunInput {
  workspace_id: WorkspaceId;
  agent_id: PrincipalId;
  channel_id: ChannelId;
  thread_root_id?: MessageId | null;
  prompt: string;
}

export interface ApprovalDecisionInput {
  workspace_id: WorkspaceId;
  run_id: AgentRunId;
  approval_id: string;
  approved: boolean;
  comment?: string;
}

export interface UpdateUiProfileInput {
  workspace_id: WorkspaceId;
  theme_name: string;
  theme_tokens: Record<string, string>;
  custom_css: string;
  sidebar_width: number;
  thread_width: number;
  layout_tree: LayoutNode | null;
}
