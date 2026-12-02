import type {
  AgentConfig,
  AgentRunId,
  Channel,
  ChannelId,
  Message,
  MessageId,
  Principal,
  PrincipalId,
} from "@taut/transport";
import {
  BellIcon,
  BookmarkIcon,
  BotIcon,
  CheckCircle2Icon,
  FileTextIcon,
  HeadphonesIcon,
  MessageSquareTextIcon,
  PlayIcon,
  PlusIcon,
  SendIcon,
  ShieldAlertIcon,
  XCircleIcon,
} from "lucide-react";
import * as React from "react";
import { extractMarkdownText } from "../utils/channels";
import type { SidebarNavSection } from "./Sidebar";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";
import { Input, Textarea } from "./ui/input";

export interface WorkspaceViewsProps {
  activeNav: Exclude<SidebarNavSection, "channel">;
  activeChannel: Channel | null;
  dmChannels: Channel[];
  messages: Message[];
  principals: Principal[];
  principalsById: Map<PrincipalId, Principal>;
  agentConfigs: AgentConfig[];
  transportKind: "tauri" | "http" | "mock";
  onBackToChannel: () => void;
  onSelectChannel: (channelId: ChannelId) => void;
  onOpenThread: (rootId: MessageId) => void;
  onTriggerAgent: (agent: Principal, prompt: string) => Promise<void>;
  onDecideApproval: (
    runId: AgentRunId,
    approvalId: string,
    approved: boolean,
  ) => Promise<void>;
  onStartHuddle: () => void;
}

export function WorkspaceViews({
  activeNav,
  activeChannel,
  dmChannels,
  messages,
  principals,
  principalsById,
  agentConfigs,
  transportKind,
  onBackToChannel,
  onSelectChannel,
  onOpenThread,
  onTriggerAgent,
  onDecideApproval,
  onStartHuddle,
}: WorkspaceViewsProps) {
  const [agentPrompts, setAgentPrompts] = React.useState<Record<string, string>>({});
  const [runningAgentId, setRunningAgentId] = React.useState<string | null>(null);

  const [canvases, setCanvases] = React.useState([
    {
      id: "canvas_1",
      title: "Taut v0 Architecture Notes",
      channel: "#engineering",
      content:
        "# Local-First Sync & FTS5\n\n- SQLite WAL + FTS5 local mirror (< 1 ms search)\n- PostgreSQL ltree nested channels with inherited ACLs\n- First-class ACP + MCP agents with approval gates",
      updatedAt: "Today",
    },
  ]);
  const [selectedCanvasId, setSelectedCanvasId] = React.useState("canvas_1");
  const activeCanvas =
    canvases.find((c) => c.id === selectedCanvasId) ?? canvases[0];

  const agentPrincipals = React.useMemo(
    () => principals.filter((p) => p.kind === "agent"),
    [principals],
  );
  const configByPrincipal = React.useMemo(
    () => new Map(agentConfigs.map((c) => [c.principal_id, c])),
    [agentConfigs],
  );

  const threadRoots = React.useMemo(
    () => messages.filter((m) => m.reply_count > 0),
    [messages],
  );

  const approvalItems = React.useMemo(() => {
    const items: Array<{
      message: Message;
      block: Extract<Message["blocks"][number], { type: "approval_card" }>;
    }> = [];
    for (const msg of messages) {
      for (const block of msg.blocks) {
        if (block.type === "approval_card") {
          items.push({ message: msg, block });
        }
      }
    }
    return items;
  }, [messages]);

  const titles: Record<Exclude<SidebarNavSection, "channel">, { title: string; subtitle: string }> = {
    threads: {
      title: "Threads",
      subtitle: "Active discussions in your current channel",
    },
    dms: {
      title: "Direct Messages",
      subtitle: "1:1 conversations with teammates and local paired agents",
    },
    activity: {
      title: "Activity",
      subtitle: "Pending agent approvals, mentions, and reactions",
    },
    later: {
      title: "Later",
      subtitle: "Saved messages and reminders synced locally",
    },
    drafts: {
      title: "Drafts & Sent",
      subtitle: "Recent messages sent across this workspace",
    },
    canvases: {
      title: "Canvases",
      subtitle: "Unlimited collaborative markdown docs per channel",
    },
    huddles: {
      title: "Huddles",
      subtitle: "Drop-in audio, video, and screen sharing (LiveKit-ready)",
    },
    agents: {
      title: "Agents & Harnesses",
      subtitle: "First-class local-paired and remote agents (ACP · MCP · Codex · T3 Code)",
    },
  };

  const meta = titles[activeNav];

  return (
    <div className="flex flex-1 flex-col min-h-0 bg-[#1a1d21]">
      <header className="flex h-[50px] shrink-0 items-center justify-between border-b border-white/8 px-6">
        <div className="flex items-center gap-3 min-w-0">
          <h2 className="text-[15.5px] font-bold tracking-tight text-zinc-100">
            {meta.title}
          </h2>
          <span className="hidden sm:inline text-xs text-zinc-400 truncate">
            {meta.subtitle}
          </span>
        </div>
        <Button variant="ghost" size="sm" onClick={onBackToChannel}>
          Back to {activeChannel?.is_dm ? activeChannel.name : `#${activeChannel?.name ?? "channel"}`}
        </Button>
      </header>

      <div className="flex-1 overflow-y-auto p-6">
        <div className="mx-auto max-w-4xl space-y-4">
          {activeNav === "agents" && (
            <div className="grid gap-3">
              {agentPrincipals.length === 0 ? (
                <div className="rounded-xl border border-white/8 bg-[#1e2126] p-8 text-center text-sm text-zinc-400">
                  No agents registered in this workspace yet.
                </div>
              ) : (
                agentPrincipals.map((agent) => {
                  const cfg = configByPrincipal.get(agent.id);
                  const prompt = agentPrompts[agent.id] ?? "";
                  return (
                    <div
                      key={agent.id}
                      className="rounded-xl border border-white/10 bg-[#202328] p-4 space-y-3"
                    >
                      <div className="flex items-start justify-between gap-3">
                        <div className="flex items-center gap-3">
                          <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-[#e0533c] text-white">
                            <BotIcon size={20} aria-hidden="true" />
                          </div>
                          <div>
                            <div className="flex items-center gap-2">
                              <span className="text-sm font-bold text-zinc-100">
                                {agent.display_name}
                              </span>
                              <span className="font-mono text-xs text-zinc-400">
                                @{agent.handle}
                              </span>
                              <Badge variant="success">Online</Badge>
                            </div>
                            <div className="mt-1 flex flex-wrap items-center gap-1.5">
                              <Badge variant="secondary">
                                {cfg?.execution_mode ?? "local_paired"}
                              </Badge>
                              <Badge variant="outline">
                                harness: {cfg?.harness ?? "acp"}
                              </Badge>
                              {cfg?.model && (
                                <Badge variant="outline">{cfg.model}</Badge>
                              )}
                              {(cfg?.capabilities ?? []).map((cap) => (
                                <Badge key={cap} variant="secondary">
                                  {cap}
                                </Badge>
                              ))}
                            </div>
                          </div>
                        </div>
                      </div>

                      <form
                        className="flex items-center gap-2"
                        onSubmit={async (e) => {
                          e.preventDefault();
                          const trimmed = prompt.trim();
                          if (!trimmed) return;
                          setRunningAgentId(agent.id);
                          try {
                            await onTriggerAgent(agent, trimmed);
                            setAgentPrompts((prev) => ({ ...prev, [agent.id]: "" }));
                            onBackToChannel();
                          } finally {
                            setRunningAgentId(null);
                          }
                        }}
                      >
                        <Input
                          value={prompt}
                          onValueChange={(val) =>
                            setAgentPrompts((prev) => ({ ...prev, [agent.id]: val }))
                          }
                          placeholder={`Run @${agent.handle} in #${activeChannel?.name ?? "engineering"}…`}
                        />
                        <Button
                          type="submit"
                          disabled={runningAgentId === agent.id || !prompt.trim()}
                        >
                          <PlayIcon size={13} aria-hidden="true" />
                          {runningAgentId === agent.id ? "Running…" : "Run"}
                        </Button>
                      </form>
                    </div>
                  );
                })
              )}
            </div>
          )}

          {activeNav === "threads" && (
            <div className="space-y-2.5">
              {threadRoots.length === 0 ? (
                <div className="rounded-xl border border-white/8 bg-[#202328] p-10 text-center">
                  <MessageSquareTextIcon
                    size={22}
                    className="mx-auto mb-2 text-zinc-500"
                    aria-hidden="true"
                  />
                  <div className="text-sm font-semibold text-zinc-200">
                    No active threads in this channel
                  </div>
                  <p className="mt-1 text-xs text-zinc-400">
                    Hover any message and click Reply in thread to start one.
                  </p>
                </div>
              ) : (
                threadRoots.map((root) => {
                  const author = principalsById.get(root.author_id);
                  return (
                    <div
                      key={root.id}
                      className="flex items-center justify-between gap-4 rounded-xl border border-white/10 bg-[#202328] p-4"
                    >
                      <div className="min-w-0 space-y-1">
                        <div className="flex items-center gap-2">
                          <span className="text-sm font-semibold text-zinc-100">
                            {author?.display_name ?? root.author_id}
                          </span>
                          <Badge variant="default">
                            {root.reply_count}{" "}
                            {root.reply_count === 1 ? "reply" : "replies"}
                          </Badge>
                        </div>
                        <p className="truncate text-[13px] text-zinc-400">
                          {extractMarkdownText(root.blocks) || "Rich message thread"}
                        </p>
                      </div>
                      <Button
                        size="sm"
                        onClick={() => onOpenThread(root.id)}
                      >
                        Open Thread
                      </Button>
                    </div>
                  );
                })
              )}
            </div>
          )}

          {activeNav === "dms" && (
            <div className="grid gap-2.5 sm:grid-cols-2">
              {dmChannels.map((dm) => (
                <button
                  key={dm.id}
                  type="button"
                  onClick={() => onSelectChannel(dm.id)}
                  className="flex cursor-pointer items-center justify-between rounded-xl border border-white/10 bg-[#202328] p-4 text-left transition-colors hover:border-white/20 hover:bg-[#25282e]"
                >
                  <div>
                    <div className="text-sm font-semibold text-zinc-100">
                      {dm.name}
                    </div>
                    <div className="mt-0.5 text-xs text-zinc-400">
                      Direct message
                    </div>
                  </div>
                  <Badge variant="outline">Open</Badge>
                </button>
              ))}
            </div>
          )}

          {activeNav === "activity" && (
            <div className="space-y-3">
              {approvalItems.length > 0 ? (
                approvalItems.map(({ message, block }) => (
                  <div
                    key={`${message.id}-${block.approval_id}`}
                    className="rounded-xl border border-white/10 bg-[#202328] p-4 space-y-2.5"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-2">
                        <ShieldAlertIcon
                          size={15}
                          className="text-amber-400"
                          aria-hidden="true"
                        />
                        <span className="text-sm font-semibold text-zinc-100">
                          {block.title}
                        </span>
                      </div>
                      <Badge
                        variant={
                          block.status === "approved"
                            ? "success"
                            : block.status === "denied"
                              ? "destructive"
                              : "warning"
                        }
                      >
                        {block.status}
                      </Badge>
                    </div>
                    <p className="text-xs text-zinc-400">{block.description}</p>
                    {block.status === "pending" && (
                      <div className="flex items-center gap-2 pt-1">
                        <Button
                          size="sm"
                          onClick={() =>
                            void onDecideApproval(
                              block.run_id,
                              block.approval_id,
                              true,
                            )
                          }
                        >
                          <CheckCircle2Icon size={13} aria-hidden="true" />
                          Approve
                        </Button>
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() =>
                            void onDecideApproval(
                              block.run_id,
                              block.approval_id,
                              false,
                            )
                          }
                        >
                          <XCircleIcon size={13} aria-hidden="true" />
                          Deny
                        </Button>
                      </div>
                    )}
                  </div>
                ))
              ) : (
                <div className="rounded-xl border border-white/8 bg-[#202328] p-10 text-center">
                  <BellIcon
                    size={22}
                    className="mx-auto mb-2 text-zinc-500"
                    aria-hidden="true"
                  />
                  <div className="text-sm font-semibold text-zinc-200">
                    All caught up
                  </div>
                  <p className="mt-1 text-xs text-zinc-400">
                    Mentions and agent approval requests will appear here.
                  </p>
                </div>
              )}
            </div>
          )}

          {activeNav === "canvases" && (
            <div className="grid gap-4 md:grid-cols-[240px_1fr]">
              <div className="space-y-2">
                <Button
                  size="sm"
                  className="w-full"
                  onClick={() => {
                    const id = `canvas_${Date.now()}`;
                    setCanvases((prev) => [
                      {
                        id,
                        title: `Untitled Canvas ${prev.length + 1}`,
                        channel: activeChannel ? `#${activeChannel.name}` : "#general",
                        content: "# New Canvas\n\nStart writing markdown notes…",
                        updatedAt: "Just now",
                      },
                      ...prev,
                    ]);
                    setSelectedCanvasId(id);
                  }}
                >
                  <PlusIcon size={14} aria-hidden="true" />
                  New Canvas
                </Button>
                <div className="space-y-1">
                  {canvases.map((c) => (
                    <button
                      key={c.id}
                      type="button"
                      onClick={() => setSelectedCanvasId(c.id)}
                      className={`flex w-full cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-left text-xs transition-colors ${
                        c.id === activeCanvas?.id
                          ? "border-white/20 bg-[#2c2f36] text-white font-medium"
                          : "border-transparent bg-[#202328] text-zinc-300 hover:bg-[#262930]"
                      }`}
                    >
                      <FileTextIcon size={14} className="shrink-0 text-zinc-400" aria-hidden="true" />
                      <div className="min-w-0 flex-1">
                        <div className="truncate">{c.title}</div>
                        <div className="text-[11px] text-zinc-500">
                          {c.channel} · {c.updatedAt}
                        </div>
                      </div>
                    </button>
                  ))}
                </div>
              </div>

              {activeCanvas && (
                <div className="rounded-xl border border-white/10 bg-[#202328] p-4 space-y-3">
                  <Input
                    aria-label="Canvas title"
                    value={activeCanvas.title}
                    onValueChange={(next) =>
                      setCanvases((prev) =>
                        prev.map((c) =>
                          c.id === activeCanvas.id ? { ...c, title: next } : c,
                        ),
                      )
                    }
                    className="font-semibold text-sm"
                  />
                  <Textarea
                    aria-label="Canvas markdown"
                    rows={12}
                    value={activeCanvas.content}
                    onValueChange={(next) =>
                      setCanvases((prev) =>
                        prev.map((c) =>
                          c.id === activeCanvas.id ? { ...c, content: next } : c,
                        ),
                      )
                    }
                    className="font-mono text-xs leading-relaxed"
                  />
                </div>
              )}
            </div>
          )}

          {activeNav === "huddles" && (
            <div className="rounded-xl border border-white/10 bg-[#202328] p-6 flex items-center justify-between gap-4">
              <div className="flex items-start gap-3">
                <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-emerald-500/15 text-emerald-400">
                  <HeadphonesIcon size={20} aria-hidden="true" />
                </div>
                <div>
                  <div className="text-sm font-semibold text-zinc-100">
                    Start a Huddle in #{activeChannel?.name ?? "engineering"}
                  </div>
                  <p className="mt-1 text-xs text-zinc-400">
                    Self-hosted LiveKit profile ready in docker-compose.yml — post a live huddle card to invite teammates.
                  </p>
                </div>
              </div>
              <Button onClick={onStartHuddle}>Start Huddle</Button>
            </div>
          )}

          {(activeNav === "later" || activeNav === "drafts") && (
            <div className="rounded-xl border border-white/10 bg-[#202328] p-10 text-center">
              {activeNav === "later" ? (
                <BookmarkIcon
                  size={22}
                  className="mx-auto mb-2 text-zinc-500"
                  aria-hidden="true"
                />
              ) : (
                <SendIcon
                  size={22}
                  className="mx-auto mb-2 text-zinc-500"
                  aria-hidden="true"
                />
              )}
              <div className="text-sm font-semibold text-zinc-200">
                {activeNav === "later" ? "Nothing saved for later" : "No unsent drafts"}
              </div>
              <p className="mt-1 text-xs text-zinc-400">
                Local-first state backed by {transportKind} transport.
              </p>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
