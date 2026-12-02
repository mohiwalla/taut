import type {
  AgentRun,
  ApprovalDecisionInput,
  AttachmentRecord,
  Channel,
  ChannelDeleteStrategy,
  ChannelId,
  ConnectWorkspaceInput,
  CreateChannelInput,
  Message,
  MessageBlock,
  MessageId,
  SearchHit,
  SendMessageInput,
  StartAgentRunInput,
  SyncEnvelope,
  UiProfile,
  UpdateUiProfileInput,
  Workspace,
  WorkspaceId,
  WorkspaceSnapshot,
} from "./types";

export type SyncListener = (envelope: SyncEnvelope) => void;

export interface TautTransport {
  readonly kind: "tauri" | "http" | "mock";

  listWorkspaces(): Promise<Workspace[]>;
  connectWorkspace(input: ConnectWorkspaceInput): Promise<WorkspaceSnapshot>;
  getWorkspaceSnapshot(workspaceId: WorkspaceId): Promise<WorkspaceSnapshot>;

  listChannels(workspaceId: WorkspaceId): Promise<Channel[]>;
  createChannel(input: CreateChannelInput): Promise<Channel>;
  moveChannel(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    newParentId: ChannelId | null,
  ): Promise<Channel>;
  deleteChannel(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    strategy: ChannelDeleteStrategy,
  ): Promise<void>;

  listMessages(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    threadRootId?: MessageId | null,
  ): Promise<Message[]>;
  sendMessage(input: SendMessageInput): Promise<Message>;
  editMessage(
    workspaceId: WorkspaceId,
    messageId: MessageId,
    blocks: MessageBlock[],
  ): Promise<Message>;
  deleteMessage(workspaceId: WorkspaceId, messageId: MessageId): Promise<void>;
  toggleReaction(
    workspaceId: WorkspaceId,
    messageId: MessageId,
    emoji: string,
  ): Promise<Message>;

  searchMessages(
    workspaceId: WorkspaceId,
    query: string,
    channelId?: ChannelId | null,
  ): Promise<SearchHit[]>;

  uploadAttachment(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    file: { name: string; mimeType: string; bytes: Uint8Array },
  ): Promise<AttachmentRecord>;

  startAgentRun(input: StartAgentRunInput): Promise<AgentRun>;
  decideApproval(input: ApprovalDecisionInput): Promise<Message | null>;

  getUiProfile(workspaceId: WorkspaceId): Promise<UiProfile>;
  saveUiProfile(input: UpdateUiProfileInput): Promise<UiProfile>;

  subscribe(listener: SyncListener): () => void;
}
