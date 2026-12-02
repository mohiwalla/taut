import type { SyncListener, TautTransport } from "./transport";
import type {
  AgentRun,
  ApprovalDecisionInput,
  AttachmentRecord,
  AuthResponse,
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

interface SessionState {
  serverUrl: string;
  token: string;
  workspace: Workspace;
  principalId: string;
  ws?: WebSocket;
}

/**
 * Direct HTTP + WebSocket transport against `taut-server`.
 * Used for browser dev/preview and future `apps/web`.
 */
export class HttpWsTransport implements TautTransport {
  readonly kind = "http" as const;
  private sessions = new Map<WorkspaceId, SessionState>();
  private listeners = new Set<SyncListener>();

  constructor(private defaultServerUrl?: string) {}

  private session(workspaceId: WorkspaceId): SessionState {
    const s = this.sessions.get(workspaceId);
    if (!s) throw new Error(`Workspace ${workspaceId} is not connected`);
    return s;
  }

  private async request<T>(
    serverUrl: string,
    path: string,
    init: RequestInit = {},
    token?: string,
  ): Promise<T> {
    const headers = new Headers(init.headers);
    if (token) headers.set("Authorization", `Bearer ${token}`);
    if (init.body && !(init.body instanceof FormData) && !headers.has("Content-Type")) {
      headers.set("Content-Type", "application/json");
    }
    const res = await fetch(`${serverUrl.replace(/\/$/, "")}${path}`, {
      ...init,
      headers,
    });
    if (!res.ok) {
      const text = await res.text().catch(() => res.statusText);
      throw new Error(`HTTP ${res.status}: ${text}`);
    }
    if (res.status === 204) return undefined as T;
    return (await res.json()) as T;
  }

  private openWs(state: SessionState): void {
    if (typeof WebSocket === "undefined") return;
    const wsUrl = state.serverUrl
      .replace(/^http:\/\//, "ws://")
      .replace(/^https:\/\//, "wss://")
      .replace(/\/$/, "");
    const ws = new WebSocket(`${wsUrl}/ws`);
    state.ws = ws;
    ws.addEventListener("open", () => {
      ws.send(JSON.stringify({ type: "authenticate", token: state.token }));
    });
    ws.addEventListener("message", (evt) => {
      try {
        const parsed = JSON.parse(String(evt.data)) as
          | { type: "event"; envelope: SyncEnvelope }
          | { type: string };
        if (parsed.type === "event" && "envelope" in parsed) {
          for (const listener of this.listeners) {
            listener(parsed.envelope);
          }
        }
      } catch {
        // ignore malformed frames
      }
    });
  }

  async listWorkspaces(): Promise<Workspace[]> {
    return Array.from(this.sessions.values()).map((s) => s.workspace);
  }

  async connectWorkspace(input: ConnectWorkspaceInput): Promise<WorkspaceSnapshot> {
    const serverUrl = input.server_url || this.defaultServerUrl || "http://localhost:3030";
    const endpoint = input.register ? "/api/v1/auth/register" : "/api/v1/auth/login";
    const body = input.register
      ? {
          email: input.email,
          password: input.password,
          display_name: input.display_name || input.email.split("@")[0] || "User",
          workspace_name: input.workspace_name,
        }
      : { email: input.email, password: input.password };
    const auth = await this.request<AuthResponse>(serverUrl, endpoint, {
      method: "POST",
      body: JSON.stringify(body),
    });
    const sessionState: SessionState = {
      serverUrl,
      token: auth.token,
      workspace: auth.workspace,
      principalId: auth.principal.id,
    };
    this.sessions.set(auth.workspace.id, sessionState);
    this.openWs(sessionState);
    return this.getWorkspaceSnapshot(auth.workspace.id);
  }

  async getWorkspaceSnapshot(workspaceId: WorkspaceId): Promise<WorkspaceSnapshot> {
    const s = this.session(workspaceId);
    const pull = await this.request<{
      workspaces: Workspace[];
      principals: WorkspaceSnapshot["principals"];
      channels: Channel[];
      agent_configs: WorkspaceSnapshot["agent_configs"];
      ui_profile: UiProfile | null;
    }>(s.serverUrl, "/api/v1/sync/pull?after_seq=0", {}, s.token);
    const workspace = pull.workspaces.find((w) => w.id === workspaceId) ?? s.workspace;
    const current =
      pull.principals.find((p) => p.id === s.principalId) ?? pull.principals[0];
    if (!current) throw new Error("No principal found in workspace snapshot");
    const ui_profile: UiProfile = pull.ui_profile ?? {
      principal_id: current.id,
      workspace_id: workspace.id,
      theme_name: "taut-dark",
      theme_tokens: {},
      custom_css: "",
      sidebar_width: 264,
      thread_width: 380,
      layout_tree: null,
      updated_at: new Date().toISOString(),
    };
    return {
      workspace,
      current_principal: current,
      principals: pull.principals,
      channels: pull.channels,
      agent_configs: pull.agent_configs,
      ui_profile,
    };
  }

  async listChannels(workspaceId: WorkspaceId): Promise<Channel[]> {
    const s = this.session(workspaceId);
    return this.request<Channel[]>(s.serverUrl, "/api/v1/channels", {}, s.token);
  }

  async createChannel(input: CreateChannelInput): Promise<Channel> {
    const s = this.session(input.workspace_id);
    return this.request<Channel>(
      s.serverUrl,
      "/api/v1/channels",
      { method: "POST", body: JSON.stringify(input) },
      s.token,
    );
  }

  async moveChannel(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    newParentId: ChannelId | null,
  ): Promise<Channel> {
    const s = this.session(workspaceId);
    return this.request<Channel>(
      s.serverUrl,
      `/api/v1/channels/${encodeURIComponent(channelId)}/move`,
      { method: "POST", body: JSON.stringify({ new_parent_id: newParentId }) },
      s.token,
    );
  }

  async deleteChannel(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    strategy: ChannelDeleteStrategy,
  ): Promise<void> {
    const s = this.session(workspaceId);
    await this.request<void>(
      s.serverUrl,
      `/api/v1/channels/${encodeURIComponent(channelId)}`,
      { method: "DELETE", body: JSON.stringify({ strategy }) },
      s.token,
    );
  }

  async listMessages(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    threadRootId?: MessageId | null,
  ): Promise<Message[]> {
    const s = this.session(workspaceId);
    const qs = threadRootId
      ? `?thread_root_id=${encodeURIComponent(threadRootId)}`
      : "";
    return this.request<Message[]>(
      s.serverUrl,
      `/api/v1/channels/${encodeURIComponent(channelId)}/messages${qs}`,
      {},
      s.token,
    );
  }

  async sendMessage(input: SendMessageInput): Promise<Message> {
    const s = this.session(input.workspace_id);
    return this.request<Message>(
      s.serverUrl,
      `/api/v1/channels/${encodeURIComponent(input.channel_id)}/messages`,
      {
        method: "POST",
        body: JSON.stringify({
          channel_id: input.channel_id,
          thread_root_id: input.thread_root_id ?? null,
          client_nonce: input.client_nonce ?? null,
          blocks: input.blocks,
        }),
      },
      s.token,
    );
  }

  async editMessage(
    workspaceId: WorkspaceId,
    messageId: MessageId,
    blocks: MessageBlock[],
  ): Promise<Message> {
    const s = this.session(workspaceId);
    return this.request<Message>(
      s.serverUrl,
      `/api/v1/messages/${encodeURIComponent(messageId)}`,
      { method: "PATCH", body: JSON.stringify({ blocks }) },
      s.token,
    );
  }

  async deleteMessage(workspaceId: WorkspaceId, messageId: MessageId): Promise<void> {
    const s = this.session(workspaceId);
    await this.request<void>(
      s.serverUrl,
      `/api/v1/messages/${encodeURIComponent(messageId)}`,
      { method: "DELETE" },
      s.token,
    );
  }

  async toggleReaction(
    workspaceId: WorkspaceId,
    messageId: MessageId,
    emoji: string,
  ): Promise<Message> {
    const s = this.session(workspaceId);
    return this.request<Message>(
      s.serverUrl,
      `/api/v1/messages/${encodeURIComponent(messageId)}/reactions`,
      { method: "POST", body: JSON.stringify({ emoji }) },
      s.token,
    );
  }

  async searchMessages(
    workspaceId: WorkspaceId,
    query: string,
    channelId?: ChannelId | null,
  ): Promise<SearchHit[]> {
    const s = this.session(workspaceId);
    const params = new URLSearchParams({ q: query });
    if (channelId) params.set("channel_id", channelId);
    return this.request<SearchHit[]>(
      s.serverUrl,
      `/api/v1/search?${params.toString()}`,
      {},
      s.token,
    );
  }

  async uploadAttachment(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    file: { name: string; mimeType: string; bytes: Uint8Array },
  ): Promise<AttachmentRecord> {
    const s = this.session(workspaceId);
    const form = new FormData();
    const copy = new Uint8Array(file.bytes.byteLength);
    copy.set(file.bytes);
    form.append("file", new Blob([copy], { type: file.mimeType }), file.name);
    return this.request<AttachmentRecord>(
      s.serverUrl,
      `/api/v1/channels/${encodeURIComponent(channelId)}/attachments`,
      { method: "POST", body: form },
      s.token,
    );
  }

  async startAgentRun(input: StartAgentRunInput): Promise<AgentRun> {
    const s = this.session(input.workspace_id);
    return this.request<AgentRun>(
      s.serverUrl,
      "/api/v1/agents/runs",
      {
        method: "POST",
        body: JSON.stringify({
          agent_id: input.agent_id,
          channel_id: input.channel_id,
          thread_root_id: input.thread_root_id ?? null,
          prompt: input.prompt,
        }),
      },
      s.token,
    );
  }

  async decideApproval(input: ApprovalDecisionInput): Promise<Message | null> {
    const s = this.session(input.workspace_id);
    return this.request<Message | null>(
      s.serverUrl,
      "/api/v1/agents/approvals",
      {
        method: "POST",
        body: JSON.stringify({
          run_id: input.run_id,
          approval_id: input.approval_id,
          approved: input.approved,
          comment: input.comment ?? null,
        }),
      },
      s.token,
    );
  }

  async getUiProfile(workspaceId: WorkspaceId): Promise<UiProfile> {
    const s = this.session(workspaceId);
    return this.request<UiProfile>(s.serverUrl, "/api/v1/ui-profile", {}, s.token);
  }

  async saveUiProfile(input: UpdateUiProfileInput): Promise<UiProfile> {
    const s = this.session(input.workspace_id);
    return this.request<UiProfile>(
      s.serverUrl,
      "/api/v1/ui-profile",
      {
        method: "PUT",
        body: JSON.stringify({
          theme_name: input.theme_name,
          theme_tokens: input.theme_tokens,
          custom_css: input.custom_css,
          sidebar_width: input.sidebar_width,
          thread_width: input.thread_width,
          layout_tree: input.layout_tree,
        }),
      },
      s.token,
    );
  }

  subscribe(listener: SyncListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }
}
