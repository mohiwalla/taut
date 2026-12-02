import type { SyncListener, TautTransport } from "./transport";
import type {
  AgentConfig,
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
  Principal,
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

function slugify(name: string): string {
  return (
    name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "_")
      .replace(/^_+|_+$/g, "") || "channel"
  );
}

function blockText(blocks: MessageBlock[]): string {
  return blocks
    .map((b) => {
      switch (b.type) {
        case "markdown":
          return b.text;
        case "code_diff":
          return `${b.file_path} ${b.unified_diff}`;
        case "agent_tool_call":
          return `${b.tool_name} ${b.summary}`;
        case "approval_card":
          return `${b.title} ${b.description}`;
        case "attachment":
          return b.filename;
        case "canvas_embed":
          return `${b.title} ${b.preview_text ?? ""}`;
        case "huddle_card":
          return `Huddle ${b.huddle_id}`;
        case "custom_widget":
          return b.title;
      }
    })
    .join(" ");
}

/**
 * Rich in-memory local demo transport for tests and standalone Vite preview.
 */
export class MockTransport implements TautTransport {
  readonly kind = "mock" as const;
  private workspaces: Workspace[] = [];
  private principals = new Map<WorkspaceId, Principal[]>();
  private agentConfigs = new Map<WorkspaceId, AgentConfig[]>();
  private channels = new Map<WorkspaceId, Channel[]>();
  private messages = new Map<WorkspaceId, Message[]>();
  private profiles = new Map<WorkspaceId, UiProfile>();
  private listeners = new Set<SyncListener>();
  private seq = 100;
  private idCounter = 1000;

  constructor() {
    this.seed();
  }

  private nextId(prefix: string): string {
    this.idCounter += 1;
    return `${prefix}_${this.idCounter}`;
  }

  private emit(workspaceId: WorkspaceId, event: SyncEnvelope["event"]): void {
    this.seq += 1;
    const envelope: SyncEnvelope = {
      seq: this.seq,
      workspace_id: workspaceId,
      timestamp: new Date().toISOString(),
      event,
    };
    for (const listener of this.listeners) {
      listener(envelope);
    }
  }

  private seed(): void {
    const now = new Date().toISOString();
    const ws1: Workspace = {
      id: "ws_taut_hq",
      name: "Taut Engineering",
      slug: "taut-eng",
      server_url: "http://localhost:3030",
      edit_history_visible: true,
      compliance_mode: false,
      created_at: now,
    };
    const ws2: Workspace = {
      id: "ws_oss_lab",
      name: "Open Agent Lab",
      slug: "agent-lab",
      server_url: "https://lab.taut.local",
      edit_history_visible: false,
      compliance_mode: false,
      created_at: now,
    };
    this.workspaces = [ws1, ws2];

    const pYou: Principal = {
      id: "u_kamal",
      workspace_id: ws1.id,
      kind: "human",
      handle: "kamal",
      display_name: "Kamal",
      avatar_url: null,
      status: "online",
      status_text: "Shipping Taut v0",
      metadata: {},
      created_at: now,
    };
    const pMaya: Principal = {
      id: "u_maya",
      workspace_id: ws1.id,
      kind: "human",
      handle: "maya",
      display_name: "Maya Lin",
      avatar_url: null,
      status: "online",
      status_text: "Reviewing FTS5 benchmarks",
      metadata: {},
      created_at: now,
    };
    const pCodex: Principal = {
      id: "a_codex",
      workspace_id: ws1.id,
      kind: "agent",
      handle: "codex",
      display_name: "Codex",
      avatar_url: null,
      status: "online",
      status_text: "Local paired · ACP",
      metadata: { harness: "codex", execution_mode: "local_paired" },
      created_at: now,
    };
    const pT3: Principal = {
      id: "a_t3code",
      workspace_id: ws1.id,
      kind: "agent",
      handle: "t3code",
      display_name: "T3 Code",
      avatar_url: null,
      status: "online",
      status_text: "Local paired · MCP",
      metadata: { harness: "t3_code", execution_mode: "local_paired" },
      created_at: now,
    };

    this.principals.set(ws1.id, [pYou, pMaya, pCodex, pT3]);
    this.agentConfigs.set(ws1.id, [
      {
        principal_id: pCodex.id,
        workspace_id: ws1.id,
        owner_principal_id: pYou.id,
        execution_mode: "local_paired",
        harness: "codex",
        model: "gpt-5.3-codex",
        capabilities: ["code_diff", "shell", "mcp"],
        endpoint_url: null,
        command: "codex",
      },
      {
        principal_id: pT3.id,
        workspace_id: ws1.id,
        owner_principal_id: pYou.id,
        execution_mode: "local_paired",
        harness: "t3_code",
        model: "claude-sonnet-4",
        capabilities: ["code_diff", "ui_customize", "mcp"],
        endpoint_url: null,
        command: "t3code",
      },
    ]);

    const chGeneral: Channel = {
      id: "ch_general",
      workspace_id: ws1.id,
      parent_id: null,
      path: "general",
      slug: "general",
      name: "general",
      topic: "Company-wide announcements & releases",
      is_private: false,
      inherit_parent_acl: true,
      is_dm: false,
      unread_count: 0,
      mention_count: 0,
      archived_at: null,
      created_at: now,
    };
    const chEng: Channel = {
      id: "ch_eng",
      workspace_id: ws1.id,
      parent_id: null,
      path: "engineering",
      slug: "engineering",
      name: "engineering",
      topic: "Core Rust, Tauri v2, and local-first architecture",
      is_private: false,
      inherit_parent_acl: true,
      is_dm: false,
      unread_count: 2,
      mention_count: 1,
      archived_at: null,
      created_at: now,
    };
    const chBackend: Channel = {
      id: "ch_backend",
      workspace_id: ws1.id,
      parent_id: chEng.id,
      path: "engineering.backend",
      slug: "backend",
      name: "backend",
      topic: "Axum, PostgreSQL ltree, and cursor sync",
      is_private: false,
      inherit_parent_acl: true,
      is_dm: false,
      unread_count: 1,
      mention_count: 0,
      archived_at: null,
      created_at: now,
    };
    const chSync: Channel = {
      id: "ch_sync",
      workspace_id: ws1.id,
      parent_id: chBackend.id,
      path: "engineering.backend.sync",
      slug: "sync",
      name: "sync",
      topic: "SQLite FTS5 mirror and catch-up cursors",
      is_private: false,
      inherit_parent_acl: true,
      is_dm: false,
      unread_count: 0,
      mention_count: 0,
      archived_at: null,
      created_at: now,
    };
    const chAgents: Channel = {
      id: "ch_agents",
      workspace_id: ws1.id,
      parent_id: chEng.id,
      path: "engineering.agents",
      slug: "agents",
      name: "agents",
      topic: "ACP + MCP harnesses, Codex & T3 Code runs",
      is_private: false,
      inherit_parent_acl: true,
      is_dm: false,
      unread_count: 0,
      mention_count: 0,
      archived_at: null,
      created_at: now,
    };
    const chSecurity: Channel = {
      id: "ch_security",
      workspace_id: ws1.id,
      parent_id: chEng.id,
      path: "engineering.security",
      slug: "security",
      name: "security",
      topic: "Private subchannel with overridden ACL",
      is_private: true,
      inherit_parent_acl: false,
      is_dm: false,
      unread_count: 0,
      mention_count: 0,
      archived_at: null,
      created_at: now,
    };
    const dmMaya: Channel = {
      id: "dm_maya",
      workspace_id: ws1.id,
      parent_id: null,
      path: "dm_maya",
      slug: "dm_maya",
      name: "Maya Lin",
      topic: null,
      is_private: true,
      inherit_parent_acl: false,
      is_dm: true,
      unread_count: 0,
      mention_count: 0,
      archived_at: null,
      created_at: now,
    };
    const dmCodex: Channel = {
      id: "dm_codex",
      workspace_id: ws1.id,
      parent_id: null,
      path: "dm_codex",
      slug: "dm_codex",
      name: "Codex (Local Agent)",
      topic: null,
      is_private: true,
      inherit_parent_acl: false,
      is_dm: true,
      unread_count: 0,
      mention_count: 0,
      archived_at: null,
      created_at: now,
    };

    this.channels.set(ws1.id, [
      chGeneral,
      chEng,
      chBackend,
      chSync,
      chAgents,
      chSecurity,
      dmMaya,
      dmCodex,
    ]);

    const msg1: Message = {
      id: "msg_1",
      workspace_id: ws1.id,
      channel_id: chEng.id,
      thread_root_id: null,
      author_id: pMaya.id,
      seq: 1,
      client_nonce: null,
      blocks: [
        {
          type: "markdown",
          text: "Local FTS5 search over 10,000 messages is hitting **4.2 ms p99** in `taut-core`. Channel switches are under **12 ms** — zero Electron tax.",
        },
      ],
      reactions: [{ emoji: "⚡", count: 2, principal_ids: [pYou.id, pMaya.id] }],
      reply_count: 2,
      latest_reply_at: now,
      edited_at: null,
      created_at: now,
    };
    const msg2: Message = {
      id: "msg_2",
      workspace_id: ws1.id,
      channel_id: chEng.id,
      thread_root_id: null,
      author_id: pCodex.id,
      seq: 2,
      client_nonce: null,
      blocks: [
        {
          type: "markdown",
          text: "Prepared the `ltree` channel reparenting patch and ran the migration tests.",
        },
        {
          type: "agent_tool_call",
          run_id: "run_seed_1",
          call_id: "tc_1",
          tool_name: "cargo_test",
          status: "succeeded",
          summary: "cargo test -p taut-core — 14 passed in 0.41s",
          input: { package: "taut-core" },
          output: { passed: 14, failed: 0 },
          duration_ms: 410,
        },
        {
          type: "code_diff",
          file_path: "crates/taut-server/migrations/0001_init.sql",
          language: "sql",
          unified_diff:
            "@@ -14,3 +14,5 @@\n CREATE EXTENSION IF NOT EXISTS ltree;\n+CREATE INDEX idx_channels_path_gist ON channels USING GIST (path);\n+CREATE INDEX idx_messages_channel_seq ON messages (channel_id, seq);",
          additions: 2,
          deletions: 0,
        },
        {
          type: "approval_card",
          run_id: "run_seed_1",
          approval_id: "appr_seed_1",
          title: "Apply migration & restart local taut-server",
          description: "Writes 0001_init.sql and runs sqlx migrate against local Postgres.",
          action_kind: "local_command",
          scope: "crates/taut-server",
          status: "pending",
          decided_by: null,
          decided_at: null,
        },
      ],
      reactions: [{ emoji: "🚀", count: 1, principal_ids: [pYou.id] }],
      reply_count: 0,
      latest_reply_at: null,
      edited_at: null,
      created_at: now,
    };
    const msg3: Message = {
      id: "msg_3",
      workspace_id: ws1.id,
      channel_id: chEng.id,
      thread_root_id: null,
      author_id: pYou.id,
      seq: 3,
      client_nonce: null,
      blocks: [
        {
          type: "markdown",
          text: "Try pressing `Up` in the composer to inline-edit this message with no time limit, `Cmd/Ctrl+K` for the Quick Switcher, or `Cmd/Ctrl+G` for local FTS search.",
        },
      ],
      reactions: [],
      reply_count: 0,
      latest_reply_at: null,
      edited_at: null,
      created_at: now,
    };
    const reply1: Message = {
      id: "msg_4",
      workspace_id: ws1.id,
      channel_id: chEng.id,
      thread_root_id: msg1.id,
      author_id: pYou.id,
      seq: 4,
      client_nonce: null,
      blocks: [
        {
          type: "markdown",
          text: "Does hard delete also purge the FTS5 index immediately?",
        },
      ],
      reactions: [],
      reply_count: 0,
      latest_reply_at: null,
      edited_at: null,
      created_at: now,
    };
    const reply2: Message = {
      id: "msg_5",
      workspace_id: ws1.id,
      channel_id: chEng.id,
      thread_root_id: msg1.id,
      author_id: pMaya.id,
      seq: 5,
      client_nonce: null,
      blocks: [
        {
          type: "markdown",
          text: "Yes — unless `compliance_mode` is enabled on the workspace, `DELETE` purges `messages`, `message_revisions`, and `messages_fts` atomically.",
        },
      ],
      reactions: [{ emoji: "✅", count: 1, principal_ids: [pYou.id] }],
      reply_count: 0,
      latest_reply_at: null,
      edited_at: null,
      created_at: now,
    };
    const msgGeneral: Message = {
      id: "msg_6",
      workspace_id: ws1.id,
      channel_id: chGeneral.id,
      thread_root_id: null,
      author_id: pYou.id,
      seq: 6,
      client_nonce: null,
      blocks: [
        {
          type: "markdown",
          text: "Welcome to **Taut** — self-hostable, local-first, Rust + `@ui-sdk` team chat with nested channels and first-class agents.",
        },
      ],
      reactions: [],
      reply_count: 0,
      latest_reply_at: null,
      edited_at: null,
      created_at: now,
    };

    this.messages.set(ws1.id, [msg1, msg2, msg3, reply1, reply2, msgGeneral]);
    this.profiles.set(ws1.id, {
      principal_id: pYou.id,
      workspace_id: ws1.id,
      theme_name: "taut-dark",
      theme_tokens: {
        "--taut-accent": "#1d9bd1",
        "--taut-bg": "#1a1d21",
        "--taut-sidebar-bg": "#191b1e",
        "--taut-surface": "#222529",
      },
      custom_css: "",
      sidebar_width: 264,
      thread_width: 390,
      layout_tree: null,
      updated_at: now,
    });

    // Second workspace seed for multi-workspace rail switching
    const pLabYou: Principal = { ...pYou, workspace_id: ws2.id };
    const chLabGeneral: Channel = {
      id: "ch_lab_general",
      workspace_id: ws2.id,
      parent_id: null,
      path: "general",
      slug: "general",
      name: "general",
      topic: "Open Agent Lab workspace",
      is_private: false,
      inherit_parent_acl: true,
      is_dm: false,
      unread_count: 0,
      mention_count: 0,
      archived_at: null,
      created_at: now,
    };
    this.principals.set(ws2.id, [pLabYou]);
    this.agentConfigs.set(ws2.id, []);
    this.channels.set(ws2.id, [chLabGeneral]);
    this.messages.set(ws2.id, [
      {
        id: "msg_lab_1",
        workspace_id: ws2.id,
        channel_id: chLabGeneral.id,
        thread_root_id: null,
        author_id: pLabYou.id,
        seq: 1,
        client_nonce: null,
        blocks: [
          {
            type: "markdown",
            text: "Switched to **Open Agent Lab** (`https://lab.taut.local`) — multi-server workspace switching works locally with zero reload.",
          },
        ],
        reactions: [],
        reply_count: 0,
        latest_reply_at: null,
        edited_at: null,
        created_at: now,
      },
    ]);
    this.profiles.set(ws2.id, {
      principal_id: pLabYou.id,
      workspace_id: ws2.id,
      theme_name: "taut-emerald",
      theme_tokens: {
        "--taut-accent": "#10b981",
        "--taut-bg": "#0f1514",
        "--taut-sidebar-bg": "#131c1a",
        "--taut-surface": "#182422",
      },
      custom_css: "",
      sidebar_width: 264,
      thread_width: 380,
      layout_tree: null,
      updated_at: now,
    });
  }

  async listWorkspaces(): Promise<Workspace[]> {
    return [...this.workspaces];
  }

  async connectWorkspace(input: ConnectWorkspaceInput): Promise<WorkspaceSnapshot> {
    const now = new Date().toISOString();
    const id = this.nextId("ws");
    const name = input.workspace_name || "Self-Hosted Team";
    const ws: Workspace = {
      id,
      name,
      slug: slugify(name),
      server_url: input.server_url,
      edit_history_visible: true,
      compliance_mode: false,
      created_at: now,
    };
    const principal: Principal = {
      id: this.nextId("u"),
      workspace_id: id,
      kind: "human",
      handle: slugify(input.display_name || input.email.split("@")[0] || "member"),
      display_name: input.display_name || input.email.split("@")[0] || "Member",
      avatar_url: null,
      status: "online",
      status_text: null,
      metadata: {},
      created_at: now,
    };
    const general: Channel = {
      id: this.nextId("ch"),
      workspace_id: id,
      parent_id: null,
      path: "general",
      slug: "general",
      name: "general",
      topic: "General workspace discussion",
      is_private: false,
      inherit_parent_acl: true,
      is_dm: false,
      unread_count: 0,
      mention_count: 0,
      archived_at: null,
      created_at: now,
    };
    this.workspaces.push(ws);
    this.principals.set(id, [principal]);
    this.agentConfigs.set(id, []);
    this.channels.set(id, [general]);
    this.messages.set(id, []);
    this.profiles.set(id, {
      principal_id: principal.id,
      workspace_id: id,
      theme_name: "taut-dark",
      theme_tokens: {},
      custom_css: "",
      sidebar_width: 264,
      thread_width: 380,
      layout_tree: null,
      updated_at: now,
    });
    return this.getWorkspaceSnapshot(id);
  }

  async getWorkspaceSnapshot(workspaceId: WorkspaceId): Promise<WorkspaceSnapshot> {
    const workspace = this.workspaces.find((w) => w.id === workspaceId);
    if (!workspace) throw new Error(`Unknown workspace ${workspaceId}`);
    const principals = this.principals.get(workspaceId) ?? [];
    const current_principal = principals[0];
    if (!current_principal) throw new Error("Workspace has no principal");
    return {
      workspace,
      current_principal,
      principals: [...principals],
      channels: [...(this.channels.get(workspaceId) ?? [])],
      agent_configs: [...(this.agentConfigs.get(workspaceId) ?? [])],
      ui_profile: this.profiles.get(workspaceId)!,
    };
  }

  async listChannels(workspaceId: WorkspaceId): Promise<Channel[]> {
    return [...(this.channels.get(workspaceId) ?? [])];
  }

  async createChannel(input: CreateChannelInput): Promise<Channel> {
    const list = this.channels.get(input.workspace_id) ?? [];
    const parent = input.parent_id
      ? list.find((c) => c.id === input.parent_id) ?? null
      : null;
    const slug = slugify(input.slug || input.name);
    const path = parent ? `${parent.path}.${slug}` : slug;
    const channel: Channel = {
      id: this.nextId("ch"),
      workspace_id: input.workspace_id,
      parent_id: parent?.id ?? null,
      path,
      slug,
      name: input.name,
      topic: input.topic ?? null,
      is_private: input.is_private ?? false,
      inherit_parent_acl: input.inherit_parent_acl ?? true,
      is_dm: input.is_dm ?? false,
      unread_count: 0,
      mention_count: 0,
      archived_at: null,
      created_at: new Date().toISOString(),
    };
    list.push(channel);
    this.channels.set(input.workspace_id, list);
    this.emit(input.workspace_id, { type: "channel_created", channel });
    return channel;
  }

  async moveChannel(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    newParentId: ChannelId | null,
  ): Promise<Channel> {
    const list = this.channels.get(workspaceId) ?? [];
    const target = list.find((c) => c.id === channelId);
    if (!target) throw new Error(`Channel ${channelId} not found`);
    const newParent = newParentId
      ? list.find((c) => c.id === newParentId) ?? null
      : null;
    const oldPrefix = target.path;
    const newPath = newParent ? `${newParent.path}.${target.slug}` : target.slug;
    target.parent_id = newParent?.id ?? null;
    target.path = newPath;
    for (const ch of list) {
      if (ch.id !== target.id && ch.path.startsWith(`${oldPrefix}.`)) {
        ch.path = `${newPath}${ch.path.slice(oldPrefix.length)}`;
      }
    }
    this.emit(workspaceId, { type: "channel_updated", channel: { ...target } });
    return { ...target };
  }

  async deleteChannel(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    strategy: ChannelDeleteStrategy,
  ): Promise<void> {
    const list = this.channels.get(workspaceId) ?? [];
    const target = list.find((c) => c.id === channelId);
    if (!target) return;
    const affected: ChannelId[] = [target.id];
    if (strategy === "cascade") {
      const remaining = list.filter((c) => {
        const drop = c.id === target.id || c.path.startsWith(`${target.path}.`);
        if (drop && c.id !== target.id) affected.push(c.id);
        return !drop;
      });
      this.channels.set(workspaceId, remaining);
      const msgs = (this.messages.get(workspaceId) ?? []).filter(
        (m) => !affected.includes(m.channel_id),
      );
      this.messages.set(workspaceId, msgs);
    } else {
      const grandparent = target.parent_id
        ? list.find((c) => c.id === target.parent_id) ?? null
        : null;
      for (const ch of list) {
        if (ch.parent_id === target.id) {
          ch.parent_id = target.parent_id;
        }
        if (ch.path.startsWith(`${target.path}.`)) {
          const suffix = ch.path.slice(target.path.length + 1);
          ch.path = grandparent ? `${grandparent.path}.${suffix}` : suffix;
          affected.push(ch.id);
        }
      }
      this.channels.set(
        workspaceId,
        list.filter((c) => c.id !== target.id),
      );
      const msgs = (this.messages.get(workspaceId) ?? []).filter(
        (m) => m.channel_id !== target.id,
      );
      this.messages.set(workspaceId, msgs);
    }
    this.emit(workspaceId, {
      type: "channel_deleted",
      channel_id: channelId,
      strategy,
      affected_channel_ids: affected,
    });
  }

  async listMessages(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    threadRootId?: MessageId | null,
  ): Promise<Message[]> {
    const all = this.messages.get(workspaceId) ?? [];
    return all
      .filter((m) => {
        if (m.channel_id !== channelId) return false;
        if (threadRootId) return m.thread_root_id === threadRootId;
        return m.thread_root_id === null;
      })
      .map((m) => ({ ...m }));
  }

  async sendMessage(input: SendMessageInput): Promise<Message> {
    const all = this.messages.get(input.workspace_id) ?? [];
    const authorId = this.principals.get(input.workspace_id)?.[0]?.id ?? "u_kamal";
    this.seq += 1;
    const now = new Date().toISOString();
    const message: Message = {
      id: this.nextId("msg"),
      workspace_id: input.workspace_id,
      channel_id: input.channel_id,
      thread_root_id: input.thread_root_id ?? null,
      author_id: authorId,
      seq: this.seq,
      client_nonce: input.client_nonce ?? null,
      blocks: input.blocks,
      reactions: [],
      reply_count: 0,
      latest_reply_at: null,
      edited_at: null,
      created_at: now,
    };
    all.push(message);
    if (message.thread_root_id) {
      const root = all.find((m) => m.id === message.thread_root_id);
      if (root) {
        root.reply_count += 1;
        root.latest_reply_at = now;
        this.emit(input.workspace_id, { type: "message_updated", message: { ...root } });
      }
    }
    this.messages.set(input.workspace_id, all);
    this.emit(input.workspace_id, { type: "message_created", message: { ...message } });
    return { ...message };
  }

  async editMessage(
    workspaceId: WorkspaceId,
    messageId: MessageId,
    blocks: MessageBlock[],
  ): Promise<Message> {
    const all = this.messages.get(workspaceId) ?? [];
    const msg = all.find((m) => m.id === messageId);
    if (!msg) throw new Error(`Message ${messageId} not found`);
    msg.blocks = blocks;
    msg.edited_at = new Date().toISOString();
    this.emit(workspaceId, { type: "message_updated", message: { ...msg } });
    return { ...msg };
  }

  async deleteMessage(workspaceId: WorkspaceId, messageId: MessageId): Promise<void> {
    const all = this.messages.get(workspaceId) ?? [];
    const target = all.find((m) => m.id === messageId);
    if (!target) return;
    const next = all.filter((m) => m.id !== messageId);
    if (target.thread_root_id) {
      const root = next.find((m) => m.id === target.thread_root_id);
      if (root && root.reply_count > 0) {
        root.reply_count -= 1;
        this.emit(workspaceId, { type: "message_updated", message: { ...root } });
      }
    }
    this.messages.set(workspaceId, next);
    this.emit(workspaceId, {
      type: "message_deleted",
      message_id: messageId,
      channel_id: target.channel_id,
      thread_root_id: target.thread_root_id,
      purged: true,
    });
  }

  async toggleReaction(
    workspaceId: WorkspaceId,
    messageId: MessageId,
    emoji: string,
  ): Promise<Message> {
    const all = this.messages.get(workspaceId) ?? [];
    const msg = all.find((m) => m.id === messageId);
    if (!msg) throw new Error(`Message ${messageId} not found`);
    const principalId = this.principals.get(workspaceId)?.[0]?.id ?? "u_kamal";
    const existing = msg.reactions.find((r) => r.emoji === emoji);
    if (existing) {
      if (existing.principal_ids.includes(principalId)) {
        existing.principal_ids = existing.principal_ids.filter((id) => id !== principalId);
        existing.count = existing.principal_ids.length;
        if (existing.count === 0) {
          msg.reactions = msg.reactions.filter((r) => r.emoji !== emoji);
        }
      } else {
        existing.principal_ids.push(principalId);
        existing.count = existing.principal_ids.length;
      }
    } else {
      msg.reactions.push({ emoji, count: 1, principal_ids: [principalId] });
    }
    this.emit(workspaceId, {
      type: "reaction_updated",
      message_id: messageId,
      channel_id: msg.channel_id,
      reactions: [...msg.reactions],
    });
    return { ...msg };
  }

  async searchMessages(
    workspaceId: WorkspaceId,
    query: string,
    channelId?: ChannelId | null,
  ): Promise<SearchHit[]> {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    const channels = this.channels.get(workspaceId) ?? [];
    const all = this.messages.get(workspaceId) ?? [];
    const hits: SearchHit[] = [];
    for (const m of all) {
      if (channelId && m.channel_id !== channelId) continue;
      const text = blockText(m.blocks);
      const idx = text.toLowerCase().indexOf(q);
      if (idx === -1) continue;
      const ch = channels.find((c) => c.id === m.channel_id);
      const start = Math.max(0, idx - 32);
      const end = Math.min(text.length, idx + q.length + 64);
      hits.push({
        message: { ...m },
        channel_name: ch?.name ?? "unknown",
        channel_path: ch?.path ?? "unknown",
        snippet: text.slice(start, end),
        rank: 1 / (idx + 1),
      });
    }
    return hits.sort((a, b) => b.rank - a.rank);
  }

  async uploadAttachment(
    workspaceId: WorkspaceId,
    channelId: ChannelId,
    file: { name: string; mimeType: string; bytes: Uint8Array },
  ): Promise<AttachmentRecord> {
    const id = this.nextId("att");
    const principalId = this.principals.get(workspaceId)?.[0]?.id ?? "u_kamal";
    return {
      id,
      workspace_id: workspaceId,
      channel_id: channelId,
      uploaded_by: principalId,
      filename: file.name,
      mime_type: file.mimeType || "application/octet-stream",
      size_bytes: file.bytes.byteLength,
      storage_key: `local/${id}/${file.name}`,
      sha256: "local-preview",
      url: `taut-attachment://${id}/${encodeURIComponent(file.name)}`,
      created_at: new Date().toISOString(),
    };
  }

  async startAgentRun(input: StartAgentRunInput): Promise<AgentRun> {
    const now = new Date().toISOString();
    const runId = this.nextId("run");
    const triggerId = this.principals.get(input.workspace_id)?.[0]?.id ?? "u_kamal";
    const run: AgentRun = {
      id: runId,
      workspace_id: input.workspace_id,
      agent_id: input.agent_id,
      channel_id: input.channel_id,
      thread_root_id: input.thread_root_id ?? null,
      triggered_by: triggerId,
      execution_mode: "local_paired",
      harness: "codex",
      status: "completed",
      harness_session_ref: `local-${runId}`,
      prompt: input.prompt,
      created_at: now,
      updated_at: now,
    };
    const all = this.messages.get(input.workspace_id) ?? [];
    this.seq += 1;
    const responseMsg: Message = {
      id: this.nextId("msg"),
      workspace_id: input.workspace_id,
      channel_id: input.channel_id,
      thread_root_id: input.thread_root_id ?? null,
      author_id: input.agent_id,
      seq: this.seq,
      client_nonce: null,
      blocks: [
        {
          type: "markdown",
          text: `Completed local run for: _${input.prompt}_`,
        },
        {
          type: "agent_tool_call",
          run_id: runId,
          call_id: this.nextId("tc"),
          tool_name: "mcp.search_messages",
          status: "succeeded",
          summary: "Inspected channel context via workspace MCP server",
          input: { channel_id: input.channel_id },
          output: { ok: true },
          duration_ms: 18,
        },
      ],
      reactions: [],
      reply_count: 0,
      latest_reply_at: null,
      edited_at: null,
      created_at: now,
    };
    all.push(responseMsg);
    this.messages.set(input.workspace_id, all);
    this.emit(input.workspace_id, { type: "agent_run_updated", run });
    this.emit(input.workspace_id, { type: "message_created", message: responseMsg });
    return run;
  }

  async decideApproval(input: ApprovalDecisionInput): Promise<Message | null> {
    const all = this.messages.get(input.workspace_id) ?? [];
    const decider = this.principals.get(input.workspace_id)?.[0]?.id ?? "u_kamal";
    const now = new Date().toISOString();
    for (const msg of all) {
      let changed = false;
      msg.blocks = msg.blocks.map((block) => {
        if (
          block.type === "approval_card" &&
          block.approval_id === input.approval_id
        ) {
          changed = true;
          return {
            ...block,
            status: input.approved ? "approved" : "denied",
            decided_by: decider,
            decided_at: now,
          };
        }
        return block;
      });
      if (changed) {
        this.emit(input.workspace_id, { type: "message_updated", message: { ...msg } });
        return { ...msg };
      }
    }
    return null;
  }

  async getUiProfile(workspaceId: WorkspaceId): Promise<UiProfile> {
    const profile = this.profiles.get(workspaceId);
    if (!profile) throw new Error(`No UI profile for ${workspaceId}`);
    return { ...profile };
  }

  async saveUiProfile(input: UpdateUiProfileInput): Promise<UiProfile> {
    const existing = await this.getUiProfile(input.workspace_id);
    const updated: UiProfile = {
      ...existing,
      theme_name: input.theme_name,
      theme_tokens: { ...input.theme_tokens },
      custom_css: input.custom_css,
      sidebar_width: input.sidebar_width,
      thread_width: input.thread_width,
      layout_tree: input.layout_tree,
      updated_at: new Date().toISOString(),
    };
    this.profiles.set(input.workspace_id, updated);
    this.emit(input.workspace_id, { type: "ui_profile_updated", profile: updated });
    return updated;
  }

  subscribe(listener: SyncListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }
}
