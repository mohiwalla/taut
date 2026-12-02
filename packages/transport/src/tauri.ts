import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { SyncListener, TautTransport } from "./transport";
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

export function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    "__TAURI_INTERNALS__" in (window as unknown as Record<string, unknown>)
  );
}

export class TauriIpcTransport implements TautTransport {
  readonly kind = "tauri" as const;

  listWorkspaces(): Promise<Workspace[]> {
    return invoke("list_workspaces");
  }

  connectWorkspace(input: ConnectWorkspaceInput): Promise<WorkspaceSnapshot> {
    return invoke("connect_workspace", { input });
  }

  getWorkspaceSnapshot(workspaceId: WorkspaceId): Promise<WorkspaceSnapshot> {
    return invoke("get_workspace_snapshot", { workspaceId });
  }

  listChannels(workspaceId: WorkspaceId): Promise<Channel[]> {
    return invoke("list_channels", { workspaceId });
  }

  createChannel(input: CreateChannelInput): Promise<Channel> {
    return invoke("create_channel", { input });
  }

  moveChannel(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    newParentId: ChannelId | null,
  ): Promise<Channel> {
    return invoke("move_channel", { workspaceId, channelId, newParentId });
  }

  deleteChannel(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    strategy: ChannelDeleteStrategy,
  ): Promise<void> {
    return invoke("delete_channel", { workspaceId, channelId, strategy });
  }

  listMessages(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    threadRootId?: MessageId | null,
  ): Promise<Message[]> {
    return invoke("list_messages", {
      workspaceId,
      channelId,
      threadRootId: threadRootId ?? null,
    });
  }

  sendMessage(input: SendMessageInput): Promise<Message> {
    return invoke("send_message", { input });
  }

  editMessage(
    workspaceId: WorkspaceId,
    messageId: MessageId,
    blocks: MessageBlock[],
  ): Promise<Message> {
    return invoke("edit_message", { workspaceId, messageId, blocks });
  }

  deleteMessage(workspaceId: WorkspaceId, messageId: MessageId): Promise<void> {
    return invoke("delete_message", { workspaceId, messageId });
  }

  toggleReaction(
    workspaceId: WorkspaceId,
    messageId: MessageId,
    emoji: string,
  ): Promise<Message> {
    return invoke("toggle_reaction", { workspaceId, messageId, emoji });
  }

  searchMessages(
    workspaceId: WorkspaceId,
    query: string,
    channelId?: ChannelId | null,
  ): Promise<SearchHit[]> {
    return invoke("search_messages", {
      workspaceId,
      query,
      channelId: channelId ?? null,
    });
  }

  uploadAttachment(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    file: { name: string; mimeType: string; bytes: Uint8Array },
  ): Promise<AttachmentRecord> {
    return invoke("upload_attachment", {
      workspaceId,
      channelId,
      filename: file.name,
      mimeType: file.mimeType,
      bytes: Array.from(file.bytes),
    });
  }

  startAgentRun(input: StartAgentRunInput): Promise<AgentRun> {
    return invoke("start_agent_run", { input });
  }

  decideApproval(input: ApprovalDecisionInput): Promise<Message | null> {
    return invoke("decide_approval", { input });
  }

  getUiProfile(workspaceId: WorkspaceId): Promise<UiProfile> {
    return invoke("get_ui_profile", { workspaceId });
  }

  saveUiProfile(input: UpdateUiProfileInput): Promise<UiProfile> {
    return invoke("save_ui_profile", { input });
  }

  subscribe(listener: SyncListener): () => void {
    let active = true;
    let unlisten: (() => void) | null = null;
    void listen<SyncEnvelope>("taut://sync", (event) => {
      if (active) listener(event.payload);
    }).then((fn) => {
      if (!active) {
        fn();
      } else {
        unlisten = fn;
      }
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }
}
