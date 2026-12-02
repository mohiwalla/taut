import type {
  AgentRunId,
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
  PrincipalId,
  SearchHit,
  SyncEnvelope,
  TautTransport,
  UiProfile,
  Workspace,
  WorkspaceId,
  WorkspaceSnapshot,
} from "@taut/transport";
import { OverlayHost } from "@ui-sdk/react/overlays";
import { useShortcut } from "@ui-sdk/react/shortcuts";
import { toast } from "@ui-sdk/react/toast";
import {
  ArrowLeftIcon,
  ArrowRightIcon,
  ClockIcon,
  FileTextIcon,
  HeadphonesIcon,
  HelpCircleIcon,
  KeyboardIcon,
  LockIcon,
  MessageSquareIcon,
  PaletteIcon,
  PaperclipIcon,
  SearchIcon,
  ShieldCheckIcon,
  StarIcon,
} from "lucide-react";
import * as React from "react";
import { useTautUiAgent } from "./agent/useTautUiAgent";
import { Composer } from "./components/Composer";
import {
  ConnectServerDialog,
  CreateChannelDialog,
  DeleteChannelDialog,
  QuickSwitcherDialog,
  SearchDialog,
  ShortcutsDialog,
} from "./components/Dialogs";
import { MessageFeed } from "./components/MessageFeed";
import { RightDrawer, type RightDrawerMode } from "./components/RightDrawer";
import { Sidebar, type SidebarNavSection } from "./components/Sidebar";
import { WorkspaceRail } from "./components/WorkspaceRail";
import { WorkspaceViews } from "./components/WorkspaceViews";
import { THEME_PRESETS, resolveThemeTokens } from "./theme/presets";
import {
  buildChannelTree,
  flattenChannelTree,
  getChannelBreadcrumb,
} from "./utils/channels";

export interface TautAppProps {
  transport: TautTransport;
  initialWorkspaceId?: WorkspaceId;
  initialChannelId?: ChannelId;
  className?: string;
}

function upsertMessage(list: Message[], incoming: Message): Message[] {
  const idx = list.findIndex((m) => m.id === incoming.id);
  if (idx === -1) {
    return [...list, incoming].sort((a, b) => a.seq - b.seq);
  }
  const next = [...list];
  next[idx] = incoming;
  return next;
}

export function TautApp({
  transport,
  initialWorkspaceId,
  initialChannelId,
  className,
}: TautAppProps) {
  const appRef = React.useRef<HTMLDivElement | null>(null);

  const [workspaces, setWorkspaces] = React.useState<Workspace[]>([]);
  const [activeWorkspaceId, setActiveWorkspaceId] =
    React.useState<WorkspaceId | null>(initialWorkspaceId ?? null);
  const [snapshot, setSnapshot] = React.useState<WorkspaceSnapshot | null>(null);
  const [channels, setChannels] = React.useState<Channel[]>([]);
  const [activeChannelId, setActiveChannelId] =
    React.useState<ChannelId | null>(initialChannelId ?? null);
  const [activeNav, setActiveNav] =
    React.useState<SidebarNavSection>("channel");
  const [expandedChannelIds, setExpandedChannelIds] = React.useState<string[]>(
    [],
  );

  const [messages, setMessages] = React.useState<Message[]>([]);
  const [editingMessageId, setEditingMessageId] =
    React.useState<MessageId | null>(null);

  const [drawerMode, setDrawerMode] = React.useState<RightDrawerMode>(null);
  const [activeThreadRootId, setActiveThreadRootId] =
    React.useState<MessageId | null>(null);
  const [threadReplies, setThreadReplies] = React.useState<Message[]>([]);

  const [profile, setProfile] = React.useState<UiProfile | null>(null);
  const [savedProfile, setSavedProfile] = React.useState<UiProfile | null>(
    null,
  );

  // Dialog states
  const [quickSwitcherOpen, setQuickSwitcherOpen] = React.useState(false);
  const [searchOpen, setSearchOpen] = React.useState(false);
  const [searchInitialQuery, setSearchInitialQuery] = React.useState("");
  const [connectOpen, setConnectOpen] = React.useState(false);
  const [createChannelOpen, setCreateChannelOpen] = React.useState(false);
  const [createChannelParentId, setCreateChannelParentId] =
    React.useState<ChannelId | null>(null);
  const [deletingChannel, setDeletingChannel] = React.useState<Channel | null>(
    null,
  );
  const [shortcutsOpen, setShortcutsOpen] = React.useState(false);

  const activeWorkspaceIdRef = React.useRef(activeWorkspaceId);
  activeWorkspaceIdRef.current = activeWorkspaceId;
  const activeChannelIdRef = React.useRef(activeChannelId);
  activeChannelIdRef.current = activeChannelId;
  const activeThreadRootIdRef = React.useRef(activeThreadRootId);
  activeThreadRootIdRef.current = activeThreadRootId;

  const applyWorkspaceSnapshot = React.useCallback(
    (snap: WorkspaceSnapshot, preferredChannelId?: ChannelId | null) => {
      setSnapshot(snap);
      setChannels(snap.channels);
      setProfile(snap.ui_profile);
      setSavedProfile(snap.ui_profile);

      const parentIds = Array.from(
        new Set(
          snap.channels
            .filter((c) => !c.is_dm && c.parent_id)
            .map((c) => c.parent_id as string),
        ),
      );
      setExpandedChannelIds(parentIds);

      const preferred =
        (preferredChannelId &&
          snap.channels.find((c) => c.id === preferredChannelId)) ||
        snap.channels.find((c) => !c.is_dm && c.slug === "engineering") ||
        snap.channels.find((c) => !c.is_dm) ||
        snap.channels[0] ||
        null;

      setActiveChannelId(preferred?.id ?? null);
      setActiveNav("channel");
      setActiveThreadRootId(null);
      setThreadReplies([]);
      setEditingMessageId(null);
    },
    [],
  );

  // Initial load
  React.useEffect(() => {
    let cancelled = false;
    void transport.listWorkspaces().then(async (list) => {
      if (cancelled) return;
      setWorkspaces(list);
      const chosen =
        (initialWorkspaceId && list.find((w) => w.id === initialWorkspaceId)) ||
        list[0];
      if (!chosen) return;
      setActiveWorkspaceId(chosen.id);
      const snap = await transport.getWorkspaceSnapshot(chosen.id);
      if (!cancelled) {
        applyWorkspaceSnapshot(snap, initialChannelId ?? null);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [transport, initialWorkspaceId, initialChannelId, applyWorkspaceSnapshot]);

  // Load channel messages whenever active workspace/channel changes
  React.useEffect(() => {
    if (!activeWorkspaceId || !activeChannelId) {
      setMessages([]);
      return;
    }
    let cancelled = false;
    void transport
      .listMessages(activeWorkspaceId, activeChannelId, null)
      .then((list) => {
        if (!cancelled) setMessages(list);
      });
    return () => {
      cancelled = true;
    };
  }, [transport, activeWorkspaceId, activeChannelId]);

  // Load thread replies when thread root changes
  React.useEffect(() => {
    if (!activeWorkspaceId || !activeChannelId || !activeThreadRootId) {
      setThreadReplies([]);
      return;
    }
    let cancelled = false;
    void transport
      .listMessages(activeWorkspaceId, activeChannelId, activeThreadRootId)
      .then((list) => {
        if (!cancelled) setThreadReplies(list);
      });
    return () => {
      cancelled = true;
    };
  }, [transport, activeWorkspaceId, activeChannelId, activeThreadRootId]);

  // Subscribe to SyncEnvelopes from transport
  React.useEffect(() => {
    const unsub = transport.subscribe((envelope: SyncEnvelope) => {
      const wsId = activeWorkspaceIdRef.current;
      if (!wsId || envelope.workspace_id !== wsId) return;
      const ev = envelope.event;

      switch (ev.type) {
        case "channel_created": {
          setChannels((prev) =>
            prev.some((c) => c.id === ev.channel.id)
              ? prev
              : [...prev, ev.channel],
          );
          if (ev.channel.parent_id) {
            setExpandedChannelIds((prev) =>
              prev.includes(ev.channel.parent_id!)
                ? prev
                : [...prev, ev.channel.parent_id!],
            );
          }
          break;
        }
        case "channel_updated": {
          setChannels((prev) =>
            prev.map((c) => (c.id === ev.channel.id ? ev.channel : c)),
          );
          break;
        }
        case "channel_deleted": {
          void transport.listChannels(wsId).then((nextChannels) => {
            setChannels(nextChannels);
            const cur = activeChannelIdRef.current;
            if (cur && !nextChannels.some((c) => c.id === cur)) {
              const fallback =
                nextChannels.find((c) => !c.is_dm) ?? nextChannels[0] ?? null;
              setActiveChannelId(fallback?.id ?? null);
            }
          });
          break;
        }
        case "message_created": {
          const msg = ev.message;
          if (msg.channel_id !== activeChannelIdRef.current) break;
          if (msg.thread_root_id === null) {
            setMessages((prev) => upsertMessage(prev, msg));
          } else if (msg.thread_root_id === activeThreadRootIdRef.current) {
            setThreadReplies((prev) => upsertMessage(prev, msg));
          }
          break;
        }
        case "message_updated": {
          const msg = ev.message;
          if (msg.channel_id !== activeChannelIdRef.current) break;
          if (msg.thread_root_id === null) {
            setMessages((prev) => upsertMessage(prev, msg));
          } else if (msg.thread_root_id === activeThreadRootIdRef.current) {
            setThreadReplies((prev) => upsertMessage(prev, msg));
          }
          break;
        }
        case "message_deleted": {
          if (ev.channel_id !== activeChannelIdRef.current) break;
          if (ev.thread_root_id === null) {
            setMessages((prev) => prev.filter((m) => m.id !== ev.message_id));
            if (activeThreadRootIdRef.current === ev.message_id) {
              setActiveThreadRootId(null);
              setDrawerMode((m) => (m === "thread" ? null : m));
            }
          } else if (ev.thread_root_id === activeThreadRootIdRef.current) {
            setThreadReplies((prev) =>
              prev.filter((m) => m.id !== ev.message_id),
            );
          }
          break;
        }
        case "reaction_updated": {
          if (ev.channel_id !== activeChannelIdRef.current) break;
          setMessages((prev) =>
            prev.map((m) =>
              m.id === ev.message_id ? { ...m, reactions: ev.reactions } : m,
            ),
          );
          setThreadReplies((prev) =>
            prev.map((m) =>
              m.id === ev.message_id ? { ...m, reactions: ev.reactions } : m,
            ),
          );
          break;
        }
        case "principal_updated": {
          setSnapshot((prev) =>
            prev
              ? {
                  ...prev,
                  principals: prev.principals.map((p) =>
                    p.id === ev.principal.id ? ev.principal : p,
                  ),
                }
              : prev,
          );
          break;
        }
        case "ui_profile_updated": {
          setProfile(ev.profile);
          setSavedProfile(ev.profile);
          break;
        }
        case "agent_run_updated":
          break;
      }
    });
    return unsub;
  }, [transport]);

  // Derived data
  const channelTree = React.useMemo(
    () => buildChannelTree(channels),
    [channels],
  );
  const flatChannels = React.useMemo(
    () => flattenChannelTree(channelTree),
    [channelTree],
  );
  const dmChannels = React.useMemo(
    () => channels.filter((c) => c.is_dm && !c.archived_at),
    [channels],
  );
  const activeChannel = React.useMemo(
    () => channels.find((c) => c.id === activeChannelId) ?? null,
    [channels, activeChannelId],
  );
  const breadcrumbChain = React.useMemo(
    () => getChannelBreadcrumb(activeChannel, channels),
    [activeChannel, channels],
  );
  const principals = snapshot?.principals ?? [];
  const principalsById = React.useMemo(
    () => new Map<PrincipalId, Principal>(principals.map((p) => [p.id, p])),
    [principals],
  );
  const currentPrincipalId = snapshot?.current_principal.id ?? "";

  const threadRoot = React.useMemo(
    () =>
      activeThreadRootId
        ? messages.find((m) => m.id === activeThreadRootId) ?? null
        : null,
    [messages, activeThreadRootId],
  );

  const resolvedTokens = React.useMemo(
    () =>
      resolveThemeTokens(
        profile?.theme_name ?? "taut-dark",
        profile?.theme_tokens,
      ),
    [profile],
  );

  // Actions
  const handleSelectWorkspace = React.useCallback(
    async (wsId: WorkspaceId) => {
      setActiveWorkspaceId(wsId);
      const snap = await transport.getWorkspaceSnapshot(wsId);
      applyWorkspaceSnapshot(snap, null);
    },
    [transport, applyWorkspaceSnapshot],
  );

  const handleSelectChannel = React.useCallback((channelId: ChannelId) => {
    setActiveChannelId(channelId);
    setActiveNav("channel");
    setEditingMessageId(null);
    setActiveThreadRootId(null);
    setDrawerMode((mode) => (mode === "thread" ? null : mode));
  }, []);

  const stepChannel = React.useCallback(
    (delta: number, unreadOnly: boolean) => {
      const list = unreadOnly
        ? flatChannels.filter((c) => c.unread_count > 0 || c.mention_count > 0)
        : flatChannels;
      if (list.length === 0) return;
      const idx = list.findIndex((c) => c.id === activeChannelId);
      const nextIdx =
        idx === -1
          ? delta > 0
            ? 0
            : list.length - 1
          : (idx + delta + list.length) % list.length;
      const target = list[nextIdx];
      if (target) handleSelectChannel(target.id);
    },
    [flatChannels, activeChannelId, handleSelectChannel],
  );

  const updateToken = React.useCallback((token: string, value: string) => {
    setProfile((prev) =>
      prev
        ? {
            ...prev,
            theme_tokens: { ...prev.theme_tokens, [token]: value },
          }
        : prev,
    );
  }, []);

  const applyPreset = React.useCallback((presetId: string) => {
    const preset = THEME_PRESETS.find((p) => p.id === presetId);
    if (!preset) return;
    setProfile((prev) =>
      prev
        ? {
            ...prev,
            theme_name: preset.id,
            theme_tokens: { ...preset.tokens },
          }
        : prev,
    );
  }, []);

  const updateSidebarWidth = React.useCallback((width: number) => {
    const clamped = Math.max(200, Math.min(420, Math.round(width)));
    setProfile((prev) => (prev ? { ...prev, sidebar_width: clamped } : prev));
  }, []);

  const updateThreadWidth = React.useCallback((width: number) => {
    const clamped = Math.max(300, Math.min(560, Math.round(width)));
    setProfile((prev) => (prev ? { ...prev, thread_width: clamped } : prev));
  }, []);

  // Agent UI Bridge (`@ui-sdk/react/agent` + `@ui-sdk/react/history`)
  const uiAgent = useTautUiAgent(
    {
      getCurrentChannelId: () => activeChannelId,
      switchChannel: handleSelectChannel,
      openSearch: (initialQuery?: string) => {
        setSearchInitialQuery(initialQuery ?? "");
        setSearchOpen(true);
      },
      closeSearch: () => setSearchOpen(false),
      getThemeToken: (token: string) => resolvedTokens[token] ?? "",
      setThemeToken: updateToken,
      getSidebarWidth: () => profile?.sidebar_width ?? 264,
      setSidebarWidth: updateSidebarWidth,
      isCustomizerOpen: () => drawerMode === "customizer",
      setCustomizerOpen: (open: boolean) =>
        setDrawerMode(open ? "customizer" : null),
    },
    appRef,
  );

  // Slack-familiar keybindings via `@ui-sdk/react/shortcuts`
  const openQuick = React.useCallback(() => setQuickSwitcherOpen((v) => !v), []);
  const openSearchDialog = React.useCallback(() => {
    setSearchInitialQuery("");
    setSearchOpen(true);
  }, []);
  const toggleThreadsNav = React.useCallback(
    () => setActiveNav((cur) => (cur === "threads" ? "channel" : "threads")),
    [],
  );
  const toggleHuddlesNav = React.useCallback(
    () => setActiveNav((cur) => (cur === "huddles" ? "channel" : "huddles")),
    [],
  );
  const toggleShortcuts = React.useCallback(
    () => setShortcutsOpen((v) => !v),
    [],
  );

  useShortcut("mod+k", openQuick, {
    allowInInput: true,
    description: "Open Quick Switcher",
  });
  useShortcut("mod+g", openSearchDialog, {
    allowInInput: true,
    description: "Open Local Search",
  });
  useShortcut("alt+arrowup", () => stepChannel(-1, false), {
    allowInInput: true,
    description: "Previous channel",
  });
  useShortcut("alt+arrowdown", () => stepChannel(1, false), {
    allowInInput: true,
    description: "Next channel",
  });
  useShortcut("alt+shift+arrowup", () => stepChannel(-1, true), {
    allowInInput: true,
    description: "Previous unread channel",
  });
  useShortcut("alt+shift+arrowdown", () => stepChannel(1, true), {
    allowInInput: true,
    description: "Next unread channel",
  });
  useShortcut("mod+shift+t", toggleThreadsNav, {
    allowInInput: true,
    description: "Toggle Threads",
  });
  useShortcut("mod+shift+h", toggleHuddlesNav, {
    allowInInput: true,
    description: "Toggle Huddles",
  });
  useShortcut("mod+/", toggleShortcuts, {
    allowInInput: true,
    description: "Show Keyboard Shortcuts",
  });

  // Transport command handlers
  const handleSendMessage = async (blocks: MessageBlock[]) => {
    if (!activeWorkspaceId || !activeChannelId) return;
    const sent = await transport.sendMessage({
      workspace_id: activeWorkspaceId,
      channel_id: activeChannelId,
      thread_root_id: null,
      blocks,
    });
    setMessages((prev) => upsertMessage(prev, sent));
  };

  const handleSendThreadReply = async (blocks: MessageBlock[]) => {
    if (!activeWorkspaceId || !activeChannelId || !activeThreadRootId) return;
    const sent = await transport.sendMessage({
      workspace_id: activeWorkspaceId,
      channel_id: activeChannelId,
      thread_root_id: activeThreadRootId,
      blocks,
    });
    setThreadReplies((prev) => upsertMessage(prev, sent));
  };

  const handleSaveEdit = async (
    messageId: MessageId,
    nextBlocks: MessageBlock[],
  ) => {
    if (!activeWorkspaceId) return;
    const updated = await transport.editMessage(
      activeWorkspaceId,
      messageId,
      nextBlocks,
    );
    setMessages((prev) =>
      prev.map((m) => (m.id === updated.id ? updated : m)),
    );
    setThreadReplies((prev) =>
      prev.map((m) => (m.id === updated.id ? updated : m)),
    );
    setEditingMessageId(null);
  };

  const handleDeleteMessage = async (messageId: MessageId) => {
    if (!activeWorkspaceId) return;
    await transport.deleteMessage(activeWorkspaceId, messageId);
    setMessages((prev) => prev.filter((m) => m.id !== messageId));
    setThreadReplies((prev) => prev.filter((m) => m.id !== messageId));
  };

  const handleToggleReaction = async (messageId: MessageId, emoji: string) => {
    if (!activeWorkspaceId) return;
    const updated = await transport.toggleReaction(
      activeWorkspaceId,
      messageId,
      emoji,
    );
    setMessages((prev) =>
      prev.map((m) => (m.id === updated.id ? updated : m)),
    );
    setThreadReplies((prev) =>
      prev.map((m) => (m.id === updated.id ? updated : m)),
    );
  };

  const handleDecideApproval = async (
    runId: AgentRunId,
    approvalId: string,
    approved: boolean,
  ) => {
    if (!activeWorkspaceId) return;
    const updated = await transport.decideApproval({
      workspace_id: activeWorkspaceId,
      run_id: runId,
      approval_id: approvalId,
      approved,
    });
    if (updated) {
      setMessages((prev) =>
        prev.map((m) => (m.id === updated.id ? updated : m)),
      );
      setThreadReplies((prev) =>
        prev.map((m) => (m.id === updated.id ? updated : m)),
      );
    }
    toast(approved ? "Agent action approved" : "Agent action denied");
  };

  const handleTriggerAgent = async (
    agent: Principal,
    prompt: string,
    threadRootId: MessageId | null = null,
  ) => {
    if (!activeWorkspaceId || !activeChannelId) return;
    await transport.startAgentRun({
      workspace_id: activeWorkspaceId,
      agent_id: agent.id,
      channel_id: activeChannelId,
      thread_root_id: threadRootId,
      prompt,
    });
  };

  const handleUploadFile = async (file: File): Promise<AttachmentRecord> => {
    if (!activeWorkspaceId || !activeChannelId) {
      throw new Error("No active channel");
    }
    const buf =
      typeof file.arrayBuffer === "function"
        ? await file.arrayBuffer()
        : new ArrayBuffer(0);
    return transport.uploadAttachment(activeWorkspaceId, activeChannelId, {
      name: file.name,
      mimeType: file.type || "application/octet-stream",
      bytes: new Uint8Array(buf),
    });
  };

  const handleEditLastMessage = () => {
    for (let i = messages.length - 1; i >= 0; i -= 1) {
      const m = messages[i];
      if (m && m.author_id === currentPrincipalId) {
        setEditingMessageId(m.id);
        return;
      }
    }
  };

  const handleCreateChannel = async (input: CreateChannelInput) => {
    const created = await transport.createChannel(input);
    setChannels((prev) =>
      prev.some((c) => c.id === created.id) ? prev : [...prev, created],
    );
    if (created.parent_id) {
      setExpandedChannelIds((prev) =>
        prev.includes(created.parent_id!) ? prev : [...prev, created.parent_id!],
      );
    }
    handleSelectChannel(created.id);
    toast.success(`Created #${created.name}`);
  };

  const handleDeleteChannel = async (
    channelId: ChannelId,
    strategy: ChannelDeleteStrategy,
  ) => {
    if (!activeWorkspaceId) return;
    await transport.deleteChannel(activeWorkspaceId, channelId, strategy);
    const nextChannels = await transport.listChannels(activeWorkspaceId);
    setChannels(nextChannels);
    if (activeChannelId && !nextChannels.some((c) => c.id === activeChannelId)) {
      const fallback =
        nextChannels.find((c) => !c.is_dm) ?? nextChannels[0] ?? null;
      setActiveChannelId(fallback?.id ?? null);
    }
    toast(
      strategy === "cascade"
        ? "Channel and subchannels deleted"
        : "Channel deleted and subchannels reparented",
    );
  };

  const handleConnectServer = async (input: ConnectWorkspaceInput) => {
    const snap = await transport.connectWorkspace(input);
    const list = await transport.listWorkspaces();
    setWorkspaces(list);
    setActiveWorkspaceId(snap.workspace.id);
    applyWorkspaceSnapshot(snap, null);
    toast.success(`Connected to ${snap.workspace.name}`);
  };

  const handleSaveProfile = async () => {
    if (!activeWorkspaceId || !profile) return;
    const saved = await transport.saveUiProfile({
      workspace_id: activeWorkspaceId,
      theme_name: profile.theme_name,
      theme_tokens: profile.theme_tokens,
      custom_css: profile.custom_css,
      sidebar_width: profile.sidebar_width,
      thread_width: profile.thread_width,
      layout_tree: profile.layout_tree,
    });
    setProfile(saved);
    setSavedProfile(saved);
    toast.success("UI profile saved");
  };

  const handleResetProfile = () => {
    if (savedProfile) {
      setProfile(savedProfile);
      toast("Reverted unsaved UI changes");
    }
  };

  const handleSearch = React.useCallback(
    async (query: string): Promise<SearchHit[]> => {
      if (!activeWorkspaceId) return [];
      return transport.searchMessages(activeWorkspaceId, query, null);
    },
    [transport, activeWorkspaceId],
  );

  const handleSlashCommand = (cmd: string) => {
    switch (cmd) {
      case "/new-channel":
        setCreateChannelParentId(activeChannelId);
        setCreateChannelOpen(true);
        break;
      case "/search":
        setSearchOpen(true);
        break;
      case "/theme":
        setDrawerMode("customizer");
        break;
      case "/shortcuts":
        setShortcutsOpen(true);
        break;
      case "/huddle":
        if (activeWorkspaceId && activeChannelId) {
          void handleSendMessage([
            {
              type: "huddle_card",
              huddle_id: `hud_${Date.now()}`,
              channel_id: activeChannelId,
              active: true,
              participant_ids: currentPrincipalId ? [currentPrincipalId] : [],
              recording_url: null,
            },
          ]);
        }
        break;
    }
  };

  // Pointer drag resizing for left sidebar and right drawer
  const startSidebarDrag = (e: React.PointerEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = profile?.sidebar_width ?? 264;
    const onMove = (ev: PointerEvent) => {
      updateSidebarWidth(startW + (ev.clientX - startX));
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const startDrawerDrag = (e: React.PointerEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = profile?.thread_width ?? 390;
    const onMove = (ev: PointerEvent) => {
      updateThreadWidth(startW - (ev.clientX - startX));
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const themeStyle = React.useMemo(() => {
    const styleObj: Record<string, string> = {};
    for (const [k, v] of Object.entries(resolvedTokens)) {
      styleObj[k] = v;
    }
    return styleObj as React.CSSProperties;
  }, [resolvedTokens]);

  const sidebarWidth = profile?.sidebar_width ?? 264;
  const drawerWidth = profile?.thread_width ?? 390;

  return (
    <div
      ref={appRef}
      className={`taut-app${className ? ` ${className}` : ""}`}
      style={themeStyle}
      data-theme={profile?.theme_name ?? "taut-dark"}
    >
      {profile?.custom_css ? (
        <style data-taut-custom-css="true">{profile.custom_css}</style>
      ) : null}

      <OverlayHost />

      <div className="taut-topbar">
        <div className="taut-topbar-left">
          <button
            type="button"
            className="taut-icon-btn"
            title="Previous channel (Alt+Up)"
            aria-label="Previous channel"
            onClick={() => stepChannel(-1, false)}
          >
            <ArrowLeftIcon size={15} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="taut-icon-btn"
            title="Next channel (Alt+Down)"
            aria-label="Next channel"
            onClick={() => stepChannel(1, false)}
          >
            <ArrowRightIcon size={15} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="taut-icon-btn"
            title="Quick Switcher (Cmd/Ctrl+K)"
            aria-label="Recent channels"
            onClick={() => setQuickSwitcherOpen(true)}
          >
            <ClockIcon size={15} aria-hidden="true" />
          </button>
        </div>

        <div className="taut-topbar-center">
          <button
            type="button"
            className="taut-topbar-search"
            aria-label="Search workspace"
            onClick={() => {
              setSearchInitialQuery("");
              setSearchOpen(true);
            }}
          >
            <SearchIcon size={13} aria-hidden="true" />
            <span>Search {snapshot?.workspace.name ?? "Taut"}</span>
            <kbd className="taut-kbd">⌘G</kbd>
          </button>
        </div>

        <div className="taut-topbar-right">
          <button
            type="button"
            className="taut-icon-btn"
            title="Keyboard shortcuts (Cmd/Ctrl+/)"
            aria-label="Help and keyboard shortcuts"
            onClick={() => setShortcutsOpen(true)}
          >
            <HelpCircleIcon size={16} aria-hidden="true" />
          </button>
        </div>
      </div>

      <div className="taut-body">
        <WorkspaceRail
          workspaces={workspaces}
          activeWorkspaceId={activeWorkspaceId}
          currentPrincipal={snapshot?.current_principal ?? null}
          activeNav={activeNav}
          transportKind={transport.kind}
          onSelectWorkspace={(id) => void handleSelectWorkspace(id)}
          onSelectNav={setActiveNav}
          onOpenConnectServer={() => setConnectOpen(true)}
        />

        <div className="taut-workspace-frame">
          <Sidebar
            workspace={snapshot?.workspace ?? null}
            width={sidebarWidth}
            channelTree={channelTree}
            dmChannels={dmChannels}
            principals={principals}
            agentConfigs={snapshot?.agent_configs ?? []}
            activeChannelId={activeChannelId}
            activeNav={activeNav}
            expandedChannelIds={expandedChannelIds}
            onExpandedChange={setExpandedChannelIds}
            onSelectChannel={handleSelectChannel}
            onSelectNav={setActiveNav}
            onOpenQuickSwitcher={() => setQuickSwitcherOpen(true)}
            onOpenSearch={() => {
              setSearchInitialQuery("");
              setSearchOpen(true);
            }}
            onToggleCustomizer={() =>
              setDrawerMode((m) => (m === "customizer" ? null : "customizer"))
            }
            onOpenCreateChannel={(parentId) => {
              setCreateChannelParentId(parentId);
              setCreateChannelOpen(true);
            }}
            onOpenDeleteChannel={(ch) => setDeletingChannel(ch)}
            onSelectAgentPrincipal={(agent) => {
              const matchingDm = dmChannels.find((d) =>
                d.slug.toLowerCase().includes(agent.handle.toLowerCase()),
              );
              if (matchingDm) {
                handleSelectChannel(matchingDm.id);
              } else {
                toast(`Mention @${agent.handle} in any channel to start a local run.`);
              }
            }}
          />

          <div
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize sidebar"
            aria-valuemin={200}
            aria-valuemax={420}
            aria-valuenow={sidebarWidth}
            tabIndex={0}
            className="taut-resize-handle"
            onPointerDown={startSidebarDrag}
            onKeyDown={(e) => {
              if (e.key === "ArrowLeft") updateSidebarWidth(sidebarWidth - 12);
              if (e.key === "ArrowRight") updateSidebarWidth(sidebarWidth + 12);
            }}
          />

          <main className="taut-main" aria-label="Main workspace pane">
            {activeNav === "channel" ? (
              <>
                <div className="taut-channel-chrome">
                  <header className="taut-channel-header">
                    <div className="taut-channel-header-left">
                      <StarIcon
                        size={15}
                        fill="currentColor"
                        className="taut-star-icon"
                        aria-hidden="true"
                      />
                      <div className="taut-breadcrumb-row">
                        <h2 className="taut-breadcrumb" aria-label="Channel path">
                          {activeChannel?.is_dm ? (
                            <span>{activeChannel.name}</span>
                          ) : (
                            breadcrumbChain.map((seg, i) => (
                              <React.Fragment key={seg.id}>
                                {i > 0 && (
                                  <span className="taut-breadcrumb-sep" aria-hidden="true">
                                    /
                                  </span>
                                )}
                                <button
                                  type="button"
                                  className="taut-breadcrumb-btn"
                                  onClick={() => handleSelectChannel(seg.id)}
                                >
                                  #{seg.name}
                                </button>
                              </React.Fragment>
                            ))
                          )}
                        </h2>

                        {activeChannel &&
                          !activeChannel.is_dm &&
                          (activeChannel.is_private ||
                            (activeChannel.parent_id &&
                              activeChannel.inherit_parent_acl)) && (
                            <span
                              className={`taut-acl-pill${activeChannel.is_private ? " taut-acl-pill-private" : ""}`}
                            >
                              {activeChannel.is_private ? (
                                <>
                                  <LockIcon size={10} aria-hidden="true" />
                                  Private
                                </>
                              ) : (
                                <>
                                  <ShieldCheckIcon size={10} aria-hidden="true" />
                                  Inherited ACL
                                </>
                              )}
                            </span>
                          )}
                      </div>
                      {activeChannel?.topic && (
                        <div className="taut-topic">{activeChannel.topic}</div>
                      )}
                    </div>

                    <div className="taut-channel-header-right">
                      <div className="taut-member-stack" title="Channel members & agents">
                        <span className="taut-member-avatars" aria-hidden="true">
                          {principals.slice(0, 3).map((p) => (
                            <span
                              key={p.id}
                              className={`taut-member-mini${p.kind === "agent" ? " taut-member-mini-agent" : ""}`}
                            >
                              {p.display_name[0]?.toUpperCase() ?? "?"}
                            </span>
                          ))}
                        </span>
                        <span>{principals.length}</span>
                      </div>
                      <button
                        type="button"
                        className="taut-icon-btn"
                        title="Start Huddle (Cmd/Ctrl+Shift+H)"
                        aria-label="Start huddle"
                        onClick={() => handleSlashCommand("/huddle")}
                      >
                        <HeadphonesIcon size={15} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        className="taut-icon-btn"
                        title="Search messages (Cmd/Ctrl+G)"
                        aria-label="Open local search"
                        onClick={() => {
                          setSearchInitialQuery("");
                          setSearchOpen(true);
                        }}
                      >
                        <SearchIcon size={15} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        className="taut-icon-btn"
                        title="Customize UI"
                        aria-label="Open UI Customizer"
                        onClick={() =>
                          setDrawerMode((m) =>
                            m === "customizer" ? null : "customizer",
                          )
                        }
                      >
                        <PaletteIcon size={15} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        className="taut-icon-btn"
                        title="Keyboard shortcuts (Cmd/Ctrl+/)"
                        aria-label="Keyboard shortcuts"
                        onClick={() => setShortcutsOpen(true)}
                      >
                        <KeyboardIcon size={15} aria-hidden="true" />
                      </button>
                    </div>
                  </header>

                  <div className="taut-channel-tabs">
                    <button
                      type="button"
                      className="taut-channel-tab taut-channel-tab-active"
                    >
                      <MessageSquareIcon size={13} aria-hidden="true" />
                      Messages
                    </button>
                    <button
                      type="button"
                      className="taut-channel-tab"
                      onClick={() => setActiveNav("canvases")}
                    >
                      <FileTextIcon size={13} aria-hidden="true" />
                      Add canvas
                    </button>
                    <button
                      type="button"
                      className="taut-channel-tab"
                      onClick={() => {
                        setSearchInitialQuery("");
                        setSearchOpen(true);
                      }}
                    >
                      <PaperclipIcon size={13} aria-hidden="true" />
                      Files and links
                    </button>
                  </div>
                </div>

            <MessageFeed
              messages={messages}
              channelName={
                activeChannel
                  ? activeChannel.is_dm
                    ? activeChannel.name
                    : `# ${activeChannel.name}`
                  : undefined
              }
              channelTopic={activeChannel?.topic}
              principalsById={principalsById}
              currentPrincipalId={currentPrincipalId}
              editingMessageId={editingMessageId}
              onStartEdit={(id) => setEditingMessageId(id)}
              onCancelEdit={() => setEditingMessageId(null)}
              onSaveEdit={handleSaveEdit}
              onDelete={handleDeleteMessage}
              onToggleReaction={handleToggleReaction}
              onOpenThread={(msg) => {
                setActiveThreadRootId(msg.id);
                setDrawerMode("thread");
              }}
              onDecideApproval={handleDecideApproval}
              onOpenCanvas={(_, title) => toast(`Opened canvas "${title}"`)}
              onJoinHuddle={(id) => toast(`Joined huddle ${id}`)}
            />

            <Composer
              ariaLabel={
                activeChannel
                  ? `Message ${activeChannel.is_dm ? activeChannel.name : `#${activeChannel.name}`}`
                  : "Message composer"
              }
              placeholder={
                activeChannel
                  ? `Message ${activeChannel.is_dm ? activeChannel.name : `#${activeChannel.name}`} — type @codex or /commands`
                  : "Select a channel to write a message..."
              }
              principals={principals}
              onSend={handleSendMessage}
              onTriggerAgent={(agent, prompt) =>
                handleTriggerAgent(agent, prompt, null)
              }
              onUploadFile={handleUploadFile}
              onEditLastMessage={handleEditLastMessage}
              onSlashCommand={handleSlashCommand}
            />
          </>
        ) : (
          <WorkspaceViews
            activeNav={activeNav}
            activeChannel={activeChannel}
            dmChannels={dmChannels}
            messages={messages}
            principals={principals}
            principalsById={principalsById}
            agentConfigs={snapshot?.agent_configs ?? []}
            transportKind={transport.kind}
            onBackToChannel={() => setActiveNav("channel")}
            onSelectChannel={handleSelectChannel}
            onOpenThread={(rootId) => {
              setActiveNav("channel");
              setActiveThreadRootId(rootId);
              setDrawerMode("thread");
            }}
            onTriggerAgent={(agent, prompt) =>
              handleTriggerAgent(agent, prompt, null)
            }
            onDecideApproval={handleDecideApproval}
            onStartHuddle={() => {
              setActiveNav("channel");
              handleSlashCommand("/huddle");
            }}
          />
        )}
      </main>

      {drawerMode && (
        <>
          <div
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize right drawer"
            aria-valuemin={300}
            aria-valuemax={560}
            aria-valuenow={drawerWidth}
            tabIndex={0}
            className="taut-resize-handle"
            onPointerDown={startDrawerDrag}
            onKeyDown={(e) => {
              if (e.key === "ArrowLeft") updateThreadWidth(drawerWidth + 12);
              if (e.key === "ArrowRight") updateThreadWidth(drawerWidth - 12);
            }}
          />
          <RightDrawer
            mode={drawerMode}
            width={drawerWidth}
            channel={activeChannel}
            threadRoot={threadRoot}
            threadReplies={threadReplies}
            principals={principals}
            principalsById={principalsById}
            currentPrincipalId={currentPrincipalId}
            editingMessageId={editingMessageId}
            profile={profile}
            resolvedTokens={resolvedTokens}
            uiAgent={uiAgent}
            onClose={() => setDrawerMode(null)}
            onStartEdit={(id) => setEditingMessageId(id)}
            onCancelEdit={() => setEditingMessageId(null)}
            onSaveEdit={handleSaveEdit}
            onDeleteMessage={handleDeleteMessage}
            onToggleReaction={handleToggleReaction}
            onDecideApproval={handleDecideApproval}
            onSendThreadReply={handleSendThreadReply}
            onTriggerAgentInThread={(agent, prompt) =>
              handleTriggerAgent(agent, prompt, activeThreadRootId)
            }
            onUploadFile={handleUploadFile}
            onApplyPreset={applyPreset}
            onUpdateToken={updateToken}
            onUpdateCustomCss={(css) =>
              setProfile((prev) => (prev ? { ...prev, custom_css: css } : prev))
            }
            onUpdateSidebarWidth={updateSidebarWidth}
            onUpdateThreadWidth={updateThreadWidth}
            onSaveProfile={handleSaveProfile}
            onResetProfile={handleResetProfile}
          />
        </>
      )}
        </div>
      </div>

      {/* Modals */}
      <QuickSwitcherDialog
        open={quickSwitcherOpen}
        onOpenChange={setQuickSwitcherOpen}
        channels={channels}
        onSelectChannel={handleSelectChannel}
        onRunAction={(action) => {
          if (action === "search") setSearchOpen(true);
          if (action === "create-channel") {
            setCreateChannelParentId(null);
            setCreateChannelOpen(true);
          }
          if (action === "customizer") setDrawerMode("customizer");
          if (action === "connect") setConnectOpen(true);
          if (action === "shortcuts") setShortcutsOpen(true);
        }}
      />

      <SearchDialog
        open={searchOpen}
        onOpenChange={setSearchOpen}
        initialQuery={searchInitialQuery}
        onSearch={handleSearch}
        onJumpToHit={(hit) => {
          handleSelectChannel(hit.message.channel_id);
        }}
      />

      <ConnectServerDialog
        open={connectOpen}
        onOpenChange={setConnectOpen}
        transportKind={transport.kind}
        onConnect={handleConnectServer}
      />

      {activeWorkspaceId && (
        <CreateChannelDialog
          open={createChannelOpen}
          onOpenChange={setCreateChannelOpen}
          workspaceId={activeWorkspaceId}
          channels={channels}
          initialParentId={createChannelParentId}
          onCreateChannel={handleCreateChannel}
        />
      )}

      <DeleteChannelDialog
        channel={deletingChannel}
        channels={channels}
        onClose={() => setDeletingChannel(null)}
        onConfirmDelete={handleDeleteChannel}
      />

      <ShortcutsDialog open={shortcutsOpen} onOpenChange={setShortcutsOpen} />
    </div>
  );
}
