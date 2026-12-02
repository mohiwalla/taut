import type {
  Channel,
  ChannelDeleteStrategy,
  ChannelId,
  ConnectWorkspaceInput,
  CreateChannelInput,
  SearchHit,
  WorkspaceId,
} from "@taut/transport";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandGroupLabel,
  CommandInput,
  CommandItem,
  CommandList,
  CommandShortcut,
} from "@ui-sdk/react/command";
import {
  AlertTriangleIcon,
  HashIcon,
  KeyboardIcon,
  LockIcon,
  PaletteIcon,
  PlusIcon,
  RotateCcwIcon,
  SearchIcon,
  ServerIcon,
  XIcon,
} from "lucide-react";
import * as React from "react";
import {
  SHORTCUT_DEFINITIONS,
  type ShortcutActionId,
  type ShortcutMap,
  displayShortcut,
  keyboardEventToCombo,
} from "../shortcuts/registry";
import {
  countDescendants,
  formatChannelBreadcrumb,
} from "../utils/channels";
import { Button, buttonVariants } from "./ui/button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "./ui/dialog";
import { Input, Label } from "./ui/input";
import { Radio, RadioGroup } from "./ui/radio-group";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "./ui/select";
import { Switch } from "./ui/switch";
import { Tabs, TabsList, TabsPanel, TabsTrigger } from "./ui/tabs";

/* -------------------------------------------------------------------------- */
/* Quick Switcher Dialog (Cmd/Ctrl+K)                                         */
/* -------------------------------------------------------------------------- */

export interface QuickSwitcherDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  channels: Channel[];
  shortcutMap: ShortcutMap;
  onSelectChannel: (channelId: ChannelId) => void;
  onRunAction: (
    action: "search" | "create-channel" | "customizer" | "connect" | "shortcuts",
  ) => void;
}

export function QuickSwitcherDialog({
  open,
  onOpenChange,
  channels,
  shortcutMap,
  onSelectChannel,
  onRunAction,
}: QuickSwitcherDialogProps) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        showClose={false}
        className="w-[min(560px,calc(100vw-32px))] p-0 overflow-hidden"
      >
        <DialogTitle className="sr-only">Quick Switcher</DialogTitle>
        <DialogDescription className="sr-only">
          Jump to a channel, direct message, or run a workspace command.
        </DialogDescription>
        <Command
          className="flex flex-col"
          onAction={(value) => {
            onOpenChange(false);
            if (value.startsWith("ch:")) {
              onSelectChannel(value.slice(3));
            } else if (value === "act:search") {
              onRunAction("search");
            } else if (value === "act:create-channel") {
              onRunAction("create-channel");
            } else if (value === "act:customizer") {
              onRunAction("customizer");
            } else if (value === "act:connect") {
              onRunAction("connect");
            } else if (value === "act:shortcuts") {
              onRunAction("shortcuts");
            }
          }}
        >
          <div className="flex h-12 items-center gap-2.5 border-b border-white/10 px-3.5">
            <SearchIcon
              size={15}
              className="shrink-0 text-zinc-400"
              aria-hidden="true"
            />
            <CommandInput
              aria-label="Jump to channel or command"
              placeholder="Jump to #channel, DM, or command..."
              className="h-full flex-1 bg-transparent text-sm text-zinc-100 placeholder:text-zinc-500 outline-none"
            />
            <DialogClose
              aria-label="Close quick switcher"
              className="inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-zinc-400 transition-colors hover:bg-white/10 hover:text-zinc-100"
            >
              <XIcon size={15} aria-hidden="true" />
            </DialogClose>
          </div>
          <CommandEmpty className="empty:hidden py-8 text-center text-sm text-zinc-500">
            No matching channels or actions.
          </CommandEmpty>
          <CommandList className="max-h-96 overflow-y-auto p-2">
            <CommandGroup className="mb-1.5">
              <CommandGroupLabel className="px-2.5 py-1.5 text-[11px] font-semibold uppercase tracking-wider text-zinc-500">
                Channels &amp; Direct Messages
              </CommandGroupLabel>
              {channels.map((ch) => {
                const crumb = formatChannelBreadcrumb(ch, channels);
                return (
                  <CommandItem
                    key={ch.id}
                    value={`ch:${ch.id}`}
                    label={`${crumb} ${ch.name} ${ch.path}`}
                    className="flex cursor-pointer items-center justify-between gap-3 rounded-md px-2.5 py-2 text-[13px] text-zinc-200 outline-none data-[highlighted]:bg-[#1264a3] data-[highlighted]:text-white"
                  >
                    <span className="inline-flex items-center gap-2 truncate">
                      {ch.is_private ? (
                        <LockIcon
                          size={13}
                          className="shrink-0 opacity-75"
                          aria-hidden="true"
                        />
                      ) : (
                        <HashIcon
                          size={13}
                          className="shrink-0 opacity-75"
                          aria-hidden="true"
                        />
                      )}
                      <span className="truncate font-medium">
                        {ch.is_dm ? ch.name : crumb.replace(/^#/, "")}
                      </span>
                    </span>
                    {ch.topic && (
                      <span className="max-w-[200px] truncate text-xs opacity-65">
                        {ch.topic}
                      </span>
                    )}
                  </CommandItem>
                );
              })}
            </CommandGroup>

            <CommandGroup>
              <CommandGroupLabel className="px-2.5 py-1.5 text-[11px] font-semibold uppercase tracking-wider text-zinc-500">
                Actions
              </CommandGroupLabel>
              <CommandItem
                value="act:search"
                label="Search messages local FTS5"
                shortcut={shortcutMap.search_workspace}
                className="flex cursor-pointer items-center justify-between gap-3 rounded-md px-2.5 py-2 text-[13px] text-zinc-200 outline-none data-[highlighted]:bg-[#1264a3] data-[highlighted]:text-white"
              >
                <span className="inline-flex items-center gap-2">
                  <SearchIcon size={13} aria-hidden="true" />
                  <span>Search messages (Local FTS5)</span>
                </span>
                <CommandShortcut className="rounded border border-white/15 bg-black/25 px-1.5 py-0.5 font-mono text-[10.5px] opacity-80" />
              </CommandItem>
              <CommandItem
                value="act:create-channel"
                label="Create channel or subchannel"
                className="flex cursor-pointer items-center justify-between gap-3 rounded-md px-2.5 py-2 text-[13px] text-zinc-200 outline-none data-[highlighted]:bg-[#1264a3] data-[highlighted]:text-white"
              >
                <span className="inline-flex items-center gap-2">
                  <PlusIcon size={13} aria-hidden="true" />
                  <span>Create Channel / Subchannel</span>
                </span>
              </CommandItem>
              <CommandItem
                value="act:customizer"
                label="Customize UI theme tokens CSS"
                className="flex cursor-pointer items-center justify-between gap-3 rounded-md px-2.5 py-2 text-[13px] text-zinc-200 outline-none data-[highlighted]:bg-[#1264a3] data-[highlighted]:text-white"
              >
                <span className="inline-flex items-center gap-2">
                  <PaletteIcon size={13} aria-hidden="true" />
                  <span>Open Live UI Customizer</span>
                </span>
              </CommandItem>
              <CommandItem
                value="act:connect"
                label="Connect or add server workspace SSO"
                className="flex cursor-pointer items-center justify-between gap-3 rounded-md px-2.5 py-2 text-[13px] text-zinc-200 outline-none data-[highlighted]:bg-[#1264a3] data-[highlighted]:text-white"
              >
                <span className="inline-flex items-center gap-2">
                  <ServerIcon size={13} aria-hidden="true" />
                  <span>Connect / Add Server</span>
                </span>
              </CommandItem>
              <CommandItem
                value="act:shortcuts"
                label="Keyboard shortcuts"
                shortcut={shortcutMap.show_shortcuts}
                className="flex cursor-pointer items-center justify-between gap-3 rounded-md px-2.5 py-2 text-[13px] text-zinc-200 outline-none data-[highlighted]:bg-[#1264a3] data-[highlighted]:text-white"
              >
                <span className="inline-flex items-center gap-2">
                  <KeyboardIcon size={13} aria-hidden="true" />
                  <span>Keyboard Shortcuts</span>
                </span>
                <CommandShortcut className="rounded border border-white/15 bg-black/25 px-1.5 py-0.5 font-mono text-[10.5px] opacity-80" />
              </CommandItem>
            </CommandGroup>
          </CommandList>
        </Command>
      </DialogContent>
    </Dialog>
  );
}

/* -------------------------------------------------------------------------- */
/* Local FTS5 Search Dialog (Cmd/Ctrl+G workspace, Cmd/Ctrl+F channel)        */
/* -------------------------------------------------------------------------- */

export interface SearchDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  initialQuery?: string;
  scopedChannel?: Channel | null;
  onClearScope?: () => void;
  onSearch: (query: string, channelId?: ChannelId | null) => Promise<SearchHit[]>;
  onJumpToHit: (hit: SearchHit) => void;
}

export function SearchDialog({
  open,
  onOpenChange,
  initialQuery = "",
  scopedChannel = null,
  onClearScope,
  onSearch,
  onJumpToHit,
}: SearchDialogProps) {
  const [query, setQuery] = React.useState(initialQuery);
  const [hits, setHits] = React.useState<SearchHit[]>([]);
  const [loading, setLoading] = React.useState(false);

  React.useEffect(() => {
    if (open) setQuery(initialQuery);
  }, [open, initialQuery]);

  React.useEffect(() => {
    if (!open) return;
    let active = true;
    const trimmed = query.trim();
    if (!trimmed) {
      setHits([]);
      return;
    }
    setLoading(true);
    void onSearch(trimmed, scopedChannel?.id ?? null)
      .then((res) => {
        if (active) setHits(res);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [open, query, scopedChannel, onSearch]);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        className="w-[min(580px,calc(100vw-32px))]"
        closeLabel="Close search"
      >
        <DialogHeader>
          <DialogTitle>
            {scopedChannel
              ? `Search in #${scopedChannel.name}`
              : "Search Workspace"}
          </DialogTitle>
          <DialogDescription>
            Instant local FTS5 search across channels, diffs, and agent runs.
          </DialogDescription>
        </DialogHeader>

        {scopedChannel && onClearScope && (
          <div className="mb-2.5 flex items-center gap-2">
            <span className="inline-flex items-center gap-1.5 rounded-md bg-[#1d9bd1]/15 px-2 py-1 text-xs font-medium text-[#1d9bd1]">
              in:#{scopedChannel.name}
              <button
                type="button"
                aria-label="Search all channels"
                onClick={onClearScope}
                className="cursor-pointer opacity-75 hover:opacity-100"
              >
                <XIcon size={12} aria-hidden="true" />
              </button>
            </span>
          </div>
        )}

        <div className="relative mb-3">
          <SearchIcon
            size={14}
            className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-zinc-500"
            aria-hidden="true"
          />
          <Input
            aria-label="Search messages"
            placeholder="Search messages (e.g. FTS5, ltree, migration)..."
            className="pl-9"
            value={query}
            onValueChange={setQuery}
          />
        </div>

        <div
          className="flex max-h-80 flex-col gap-1.5 overflow-y-auto"
          role="list"
          aria-label="Search results"
        >
          {loading ? (
            <div className="py-8 text-center text-xs text-zinc-500">
              Searching local index…
            </div>
          ) : !query.trim() ? (
            <div className="py-8 text-center text-xs text-zinc-500">
              Type keywords to query local SQLite FTS5.
            </div>
          ) : hits.length === 0 ? (
            <div className="py-8 text-center text-xs text-zinc-500">
              No messages matched “{query}”.
            </div>
          ) : (
            hits.map((hit) => (
              <button
                key={hit.message.id}
                type="button"
                role="listitem"
                className="w-full cursor-pointer rounded-lg border border-white/8 bg-[#141619] p-3 text-left transition-colors hover:border-white/20 hover:bg-[#191c20]"
                onClick={() => {
                  onJumpToHit(hit);
                  onOpenChange(false);
                }}
              >
                <span className="inline-block rounded bg-[#1d9bd1]/15 px-1.5 py-0.5 text-[11px] font-medium text-[#1d9bd1]">
                  #{hit.channel_path.replace(/\./g, " / #")}
                </span>
                <p className="mt-1.5 text-[13px] leading-relaxed text-zinc-300">
                  {hit.snippet}
                </p>
              </button>
            ))
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

/* -------------------------------------------------------------------------- */
/* Connect / Add Server Dialog (Email/Password + Google & Microsoft SSO)      */
/* -------------------------------------------------------------------------- */

export interface ConnectServerDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  transportKind: "tauri" | "http" | "mock";
  onConnect: (input: ConnectWorkspaceInput) => Promise<void>;
}

export function ConnectServerDialog({
  open,
  onOpenChange,
  transportKind,
  onConnect,
}: ConnectServerDialogProps) {
  const [authMode, setAuthMode] = React.useState<"login" | "register">("login");
  const [serverUrl, setServerUrl] = React.useState("http://localhost:3030");
  const [email, setEmail] = React.useState("");
  const [password, setPassword] = React.useState("");
  const [displayName, setDisplayName] = React.useState("");
  const [workspaceName, setWorkspaceName] = React.useState("");
  const [submitting, setSubmitting] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);
  const [ssoNotice, setSsoNotice] = React.useState<{
    provider: "Google" | "Microsoft";
    url: string;
  } | null>(null);

  const normalizedBase =
    serverUrl.trim().replace(/\/+$/, "") || "http://localhost:3030";
  const googleSsoUrl = `${normalizedBase}/api/v1/auth/oidc/google/start`;
  const microsoftSsoUrl = `${normalizedBase}/api/v1/auth/oidc/microsoft/start`;

  const handleSso = (provider: "Google" | "Microsoft", url: string) => {
    setError(null);
    if (transportKind === "mock") {
      setSsoNotice({ provider, url });
      return;
    }
    if (typeof window !== "undefined") {
      window.open(url, "_blank", "noopener,noreferrer");
    }
    setSsoNotice({ provider, url });
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!email.trim() || !password) {
      setError("Email and password are required.");
      return;
    }
    setSubmitting(true);
    try {
      await onConnect({
        server_url: normalizedBase,
        email: email.trim(),
        password,
        display_name: displayName.trim() || undefined,
        workspace_name: workspaceName.trim() || undefined,
        register: authMode === "register",
      });
      setEmail("");
      setPassword("");
      setDisplayName("");
      setWorkspaceName("");
      setSsoNotice(null);
      onOpenChange(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to connect server");
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent closeLabel="Close connect dialog">
        <DialogHeader>
          <DialogTitle>Connect or Add Server</DialogTitle>
          <DialogDescription>
            Sign in to any self-hosted Taut server with email/password or OIDC SSO.
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-4">
          <div className="space-y-1.5">
            <Label htmlFor="taut-server-url">Server URL</Label>
            <Input
              id="taut-server-url"
              aria-label="Server URL"
              value={serverUrl}
              onValueChange={setServerUrl}
              placeholder="https://chat.yourcompany.com"
            />
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <Button
              type="button"
              variant="outline"
              className="h-9 w-full"
              data-sso-url={googleSsoUrl}
              onClick={() => handleSso("Google", googleSsoUrl)}
            >
              <span
                className="inline-flex h-4 w-4 items-center justify-center rounded bg-white/10 text-[10px] font-bold"
                aria-hidden="true"
              >
                G
              </span>
              Continue with Google
            </Button>
            <Button
              type="button"
              variant="outline"
              className="h-9 w-full"
              data-sso-url={microsoftSsoUrl}
              onClick={() => handleSso("Microsoft", microsoftSsoUrl)}
            >
              <span
                className="inline-flex h-4 w-4 items-center justify-center rounded bg-white/10 text-[10px] font-bold"
                aria-hidden="true"
              >
                M
              </span>
              Continue with Microsoft
            </Button>
          </div>

          {ssoNotice && (
            <div
              className="rounded-lg border border-white/10 bg-[#141619] p-3 text-xs text-zinc-400 break-all"
              role="status"
              data-sso-url={ssoNotice.url}
            >
              <strong className="text-zinc-200">
                {ssoNotice.provider} OIDC:
              </strong>{" "}
              {transportKind === "mock" ? (
                <>
                  Offline mock preview active — in live mode this redirects to{" "}
                  <code className="text-amber-400">{ssoNotice.url}</code>.
                </>
              ) : (
                <>
                  Opened OIDC flow at{" "}
                  <code className="text-amber-400">{ssoNotice.url}</code>.
                </>
              )}
            </div>
          )}

          <div className="relative flex items-center py-0.5">
            <div className="flex-1 border-t border-white/10" />
            <span className="px-3 text-[11px] text-zinc-500">
              or continue with email
            </span>
            <div className="flex-1 border-t border-white/10" />
          </div>

          <Tabs
            value={authMode}
            onValueChange={(v) => {
              if (v === "login" || v === "register") setAuthMode(v);
            }}
          >
            <TabsList className="mb-3">
              <TabsTrigger value="login">Sign In</TabsTrigger>
              <TabsTrigger value="register">Register Account</TabsTrigger>
            </TabsList>

            <form
              onSubmit={(e) => void handleSubmit(e)}
              className="space-y-3"
            >
              <TabsPanel value="login" />
              <TabsPanel value="register">
                <div className="grid grid-cols-2 gap-3 mb-3">
                  <div className="space-y-1.5">
                    <Label htmlFor="taut-reg-display">Display Name</Label>
                    <Input
                      id="taut-reg-display"
                      value={displayName}
                      onValueChange={setDisplayName}
                      placeholder="Alex Rivera"
                    />
                  </div>
                  <div className="space-y-1.5">
                    <Label htmlFor="taut-reg-ws">Workspace Name</Label>
                    <Input
                      id="taut-reg-ws"
                      value={workspaceName}
                      onValueChange={setWorkspaceName}
                      placeholder="Acme Corp"
                    />
                  </div>
                </div>
              </TabsPanel>

              <div className="space-y-1.5">
                <Label htmlFor="taut-auth-email">Email</Label>
                <Input
                  id="taut-auth-email"
                  type="email"
                  value={email}
                  onValueChange={setEmail}
                  placeholder="you@company.com"
                />
              </div>

              <div className="space-y-1.5">
                <Label htmlFor="taut-auth-password">Password</Label>
                <Input
                  id="taut-auth-password"
                  type="password"
                  value={password}
                  onValueChange={setPassword}
                  placeholder="••••••••••••"
                />
              </div>

              {error && (
                <div
                  className="rounded-md border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-300"
                  role="alert"
                >
                  {error}
                </div>
              )}

              <DialogFooter>
                <DialogClose className={buttonVariants({ variant: "ghost" })}>
                  Cancel
                </DialogClose>
                <Button type="submit" disabled={submitting}>
                  {submitting
                    ? "Connecting…"
                    : authMode === "register"
                      ? "Create & Connect"
                      : "Connect Workspace"}
                </Button>
              </DialogFooter>
            </form>
          </Tabs>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/* -------------------------------------------------------------------------- */
/* Create Channel / Nested Subchannel Dialog                                  */
/* -------------------------------------------------------------------------- */

const ROOT_PARENT_VALUE = "__root__";

export interface CreateChannelDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  workspaceId: WorkspaceId;
  channels: Channel[];
  initialParentId: ChannelId | null;
  onCreateChannel: (input: CreateChannelInput) => Promise<void>;
}

export function CreateChannelDialog({
  open,
  onOpenChange,
  workspaceId,
  channels,
  initialParentId,
  onCreateChannel,
}: CreateChannelDialogProps) {
  const [name, setName] = React.useState("");
  const [parentId, setParentId] = React.useState<string>(
    initialParentId ?? ROOT_PARENT_VALUE,
  );
  const [topic, setTopic] = React.useState("");
  const [isPrivate, setIsPrivate] = React.useState(false);
  const [inheritAcl, setInheritAcl] = React.useState(true);
  const [submitting, setSubmitting] = React.useState(false);

  React.useEffect(() => {
    if (open) {
      setName("");
      setTopic("");
      setIsPrivate(false);
      setInheritAcl(true);
      setParentId(initialParentId ?? ROOT_PARENT_VALUE);
    }
  }, [open, initialParentId]);

  const regularChannels = React.useMemo(
    () => channels.filter((c) => !c.is_dm && !c.archived_at),
    [channels],
  );

  const hasParent = parentId !== ROOT_PARENT_VALUE && parentId !== "";

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) return;
    setSubmitting(true);
    try {
      await onCreateChannel({
        workspace_id: workspaceId,
        parent_id: hasParent ? parentId : null,
        name: trimmed,
        topic: topic.trim() || undefined,
        is_private: isPrivate,
        inherit_parent_acl: inheritAcl,
      });
      onOpenChange(false);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        className="w-[min(460px,calc(100vw-32px))]"
        closeLabel="Close create channel dialog"
      >
        <DialogHeader>
          <DialogTitle>
            {hasParent ? "Create Subchannel" : "Create Channel"}
          </DialogTitle>
          <DialogDescription>
            Nest channels to arbitrary depth with inherited or custom ACLs.
          </DialogDescription>
        </DialogHeader>

        <form onSubmit={(e) => void handleSubmit(e)} className="space-y-4">
          <div className="space-y-1.5">
            <Label htmlFor="taut-ch-name">Channel Name</Label>
            <Input
              id="taut-ch-name"
              aria-label="Channel name"
              value={name}
              onValueChange={setName}
              placeholder="e.g. migrations"
              required
            />
          </div>

          <div className="space-y-1.5">
            <Label>Parent Channel (optional)</Label>
            <Select
              value={parentId}
              onValueChange={(next) => {
                if (typeof next === "string") setParentId(next);
              }}
            >
              <SelectTrigger aria-label="Parent channel">
                <SelectValue placeholder="None (top-level channel)" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ROOT_PARENT_VALUE}>
                  None (top-level channel)
                </SelectItem>
                {regularChannels.map((ch) => (
                  <SelectItem key={ch.id} value={ch.id}>
                    {formatChannelBreadcrumb(ch, channels)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="taut-ch-topic">Topic (optional)</Label>
            <Input
              id="taut-ch-topic"
              aria-label="Channel topic"
              value={topic}
              onValueChange={setTopic}
              placeholder="What is this channel about?"
            />
          </div>

          <div className="space-y-3 rounded-lg border border-white/8 bg-[#141619] p-3.5">
            <div className="flex items-center justify-between gap-4">
              <div className="space-y-0.5">
                <div className="text-[13px] font-medium text-zinc-100">
                  Private Channel
                </div>
                <div className="text-xs text-zinc-400">
                  Restrict membership with lock icon
                </div>
              </div>
              <Switch
                aria-label="Private channel"
                checked={isPrivate}
                onCheckedChange={setIsPrivate}
              />
            </div>

            {hasParent && (
              <div className="flex items-center justify-between gap-4 border-t border-white/8 pt-3">
                <div className="space-y-0.5">
                  <div className="text-[13px] font-medium text-zinc-100">
                    Inherit Parent ACL
                  </div>
                  <div className="text-xs text-zinc-400">
                    Carry parent permissions automatically
                  </div>
                </div>
                <Switch
                  aria-label="Inherit parent ACL"
                  checked={inheritAcl}
                  onCheckedChange={setInheritAcl}
                />
              </div>
            )}
          </div>

          <DialogFooter>
            <DialogClose className={buttonVariants({ variant: "ghost" })}>
              Cancel
            </DialogClose>
            <Button type="submit" disabled={submitting || !name.trim()}>
              {submitting ? "Creating…" : "Create Channel"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/* -------------------------------------------------------------------------- */
/* Move / Reparent Channel Dialog                                             */
/* -------------------------------------------------------------------------- */

export interface MoveChannelDialogProps {
  channel: Channel | null;
  channels: Channel[];
  onClose: () => void;
  onMoveChannel: (
    channelId: ChannelId,
    newParentId: ChannelId | null,
  ) => Promise<void>;
}

export function MoveChannelDialog({
  channel,
  channels,
  onClose,
  onMoveChannel,
}: MoveChannelDialogProps) {
  const [targetParent, setTargetParent] = React.useState<string>(
    ROOT_PARENT_VALUE,
  );
  const [moving, setMoving] = React.useState(false);

  React.useEffect(() => {
    if (channel) {
      setTargetParent(channel.parent_id ?? ROOT_PARENT_VALUE);
    }
  }, [channel]);

  const validTargets = React.useMemo(() => {
    if (!channel) return [];
    const prefix = `${channel.path}.`;
    return channels.filter(
      (c) =>
        !c.is_dm &&
        !c.archived_at &&
        c.id !== channel.id &&
        !c.path.startsWith(prefix),
    );
  }, [channel, channels]);

  const handleConfirm = async () => {
    if (!channel) return;
    setMoving(true);
    try {
      const nextParent =
        targetParent === ROOT_PARENT_VALUE ? null : targetParent;
      await onMoveChannel(channel.id, nextParent);
      onClose();
    } finally {
      setMoving(false);
    }
  };

  return (
    <Dialog
      open={Boolean(channel)}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent
        className="w-[min(440px,calc(100vw-32px))]"
        closeLabel="Close move channel dialog"
      >
        <DialogHeader>
          <DialogTitle>Move #{channel?.name ?? "channel"}</DialogTitle>
          <DialogDescription>
            Reparent this channel and all of its nested subchannels in the ltree hierarchy.
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-1.5">
          <Label>New Parent Channel</Label>
          <Select
            value={targetParent}
            onValueChange={(next) => {
              if (typeof next === "string") setTargetParent(next);
            }}
          >
            <SelectTrigger aria-label="New parent channel">
              <SelectValue placeholder="None (top-level channel)" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ROOT_PARENT_VALUE}>
                None (top-level channel)
              </SelectItem>
              {validTargets.map((ch) => (
                <SelectItem key={ch.id} value={ch.id}>
                  {formatChannelBreadcrumb(ch, channels)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        <DialogFooter>
          <Button type="button" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="button"
            disabled={moving}
            onClick={() => void handleConfirm()}
          >
            {moving ? "Moving…" : "Move Channel"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/* -------------------------------------------------------------------------- */
/* Delete Channel Dialog (Cascade vs Reparent strategy)                       */
/* -------------------------------------------------------------------------- */

export interface DeleteChannelDialogProps {
  channel: Channel | null;
  channels: Channel[];
  onClose: () => void;
  onConfirmDelete: (
    channelId: ChannelId,
    strategy: ChannelDeleteStrategy,
  ) => Promise<void>;
}

export function DeleteChannelDialog({
  channel,
  channels,
  onClose,
  onConfirmDelete,
}: DeleteChannelDialogProps) {
  const [strategy, setStrategy] =
    React.useState<ChannelDeleteStrategy>("reparent_to_parent");
  const [deleting, setDeleting] = React.useState(false);

  React.useEffect(() => {
    if (channel) setStrategy("reparent_to_parent");
  }, [channel]);

  const descendants = channel ? countDescendants(channel, channels) : 0;

  const handleConfirm = async () => {
    if (!channel) return;
    setDeleting(true);
    try {
      await onConfirmDelete(channel.id, strategy);
      onClose();
    } finally {
      setDeleting(false);
    }
  };

  return (
    <Dialog
      open={Boolean(channel)}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent
        className="w-[min(460px,calc(100vw-32px))]"
        closeLabel="Close delete channel dialog"
      >
        <DialogHeader>
          <div className="flex items-start gap-2.5">
            <AlertTriangleIcon
              size={18}
              className="mt-0.5 shrink-0 text-amber-400"
              aria-hidden="true"
            />
            <div>
              <DialogTitle>Delete #{channel?.name ?? "channel"}</DialogTitle>
              <DialogDescription>
                {descendants > 0
                  ? `This channel has ${descendants} nested ${descendants === 1 ? "subchannel" : "subchannels"}. Choose how to handle them:`
                  : "This permanently removes the channel and purges its local index."}
              </DialogDescription>
            </div>
          </div>
        </DialogHeader>

        <RadioGroup
          aria-label="Subchannel delete strategy"
          value={strategy}
          onValueChange={(v) => {
            if (v === "cascade" || v === "reparent_to_parent") {
              setStrategy(v);
            }
          }}
        >
          <label className="flex cursor-pointer items-start gap-3 rounded-lg border border-white/10 bg-[#141619] p-3.5 transition-colors hover:border-white/20">
            <Radio value="reparent_to_parent" />
            <div className="space-y-0.5">
              <div className="text-[13px] font-medium text-zinc-100">
                Reparent subchannels to parent
              </div>
              <div className="text-xs text-zinc-400">
                Keep nested subchannels and move them up one level in the tree.
              </div>
            </div>
          </label>

          <label className="flex cursor-pointer items-start gap-3 rounded-lg border border-white/10 bg-[#141619] p-3.5 transition-colors hover:border-rose-500/35">
            <Radio value="cascade" />
            <div className="space-y-0.5">
              <div className="text-[13px] font-medium text-zinc-100">
                Cascade delete subchannels
              </div>
              <div className="text-xs text-zinc-400">
                Permanently delete this channel and every nested descendant under it.
              </div>
            </div>
          </label>
        </RadioGroup>

        <DialogFooter>
          <Button type="button" variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="button"
            variant="destructive"
            disabled={deleting}
            onClick={() => void handleConfirm()}
          >
            {deleting ? "Deleting…" : "Confirm Delete"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/* -------------------------------------------------------------------------- */
/* Remappable Keyboard Shortcuts Dialog (Cmd/Ctrl+/)                          */
/* -------------------------------------------------------------------------- */

export interface ShortcutsDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  shortcutMap: ShortcutMap;
  onRemapShortcut: (actionId: ShortcutActionId, nextKeys: string) => void;
  onResetShortcuts: () => void;
}

export function ShortcutsDialog({
  open,
  onOpenChange,
  shortcutMap,
  onRemapShortcut,
  onResetShortcuts,
}: ShortcutsDialogProps) {
  const [recordingId, setRecordingId] =
    React.useState<ShortcutActionId | null>(null);

  React.useEffect(() => {
    if (!open) setRecordingId(null);
  }, [open]);

  React.useEffect(() => {
    if (!recordingId) return;
    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setRecordingId(null);
        return;
      }
      const combo = keyboardEventToCombo(e);
      if (combo) {
        onRemapShortcut(recordingId, combo);
        setRecordingId(null);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [recordingId, onRemapShortcut]);

  const categories: Array<"Navigation" | "Views" | "Workspace"> = [
    "Navigation",
    "Views",
    "Workspace",
  ];

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        className="w-[min(540px,calc(100vw-32px))]"
        closeLabel="Close shortcuts"
      >
        <DialogHeader>
          <DialogTitle>Keyboard Shortcuts</DialogTitle>
          <DialogDescription>
            Slack-familiar defaults powered by @ui-sdk/core Shortcuts. Click any keycap to remap it.
          </DialogDescription>
        </DialogHeader>

        <div className="max-h-[58vh] space-y-4 overflow-y-auto pr-1">
          {categories.map((cat) => (
            <div key={cat} className="space-y-1.5">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-500">
                {cat}
              </div>
              {SHORTCUT_DEFINITIONS.filter((d) => d.category === cat).map(
                (def) => {
                  const isRecording = recordingId === def.id;
                  const keys = shortcutMap[def.id] ?? def.defaultKeys;
                  return (
                    <div
                      key={def.id}
                      className="flex items-center justify-between gap-3 rounded-md border border-white/6 bg-[#141619] px-3 py-2 text-[13px] text-zinc-200"
                    >
                      <span>{def.label}</span>
                      <button
                        type="button"
                        aria-label={`Remap ${def.label}`}
                        onClick={() =>
                          setRecordingId(isRecording ? null : def.id)
                        }
                        className={`cursor-pointer rounded border px-2 py-0.5 font-mono text-[11px] transition-colors ${
                          isRecording
                            ? "border-[#1d9bd1] bg-[#1d9bd1]/20 text-[#60c2ec]"
                            : "border-white/12 bg-[#1c1e22] text-zinc-300 hover:border-white/30"
                        }`}
                      >
                        {isRecording ? "Press keys…" : displayShortcut(keys)}
                      </button>
                    </div>
                  );
                },
              )}
            </div>
          ))}

          <div className="space-y-1.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-500">
              Message &amp; Landmark Controls
            </div>
            <div className="flex items-center justify-between rounded-md border border-white/6 bg-[#141619] px-3 py-2 text-[13px] text-zinc-200">
              <span>Inline edit last message (empty composer)</span>
              <kbd className="rounded border border-white/12 bg-[#1c1e22] px-2 py-0.5 font-mono text-[11px] text-zinc-400">
                ↑
              </kbd>
            </div>
            <div className="flex items-center justify-between rounded-md border border-white/6 bg-[#141619] px-3 py-2 text-[13px] text-zinc-200">
              <span>Focused message: Thread / Edit / React / Delete</span>
              <kbd className="rounded border border-white/12 bg-[#1c1e22] px-2 py-0.5 font-mono text-[11px] text-zinc-400">
                T · E · R · ⌫
              </kbd>
            </div>
            <div className="flex items-center justify-between rounded-md border border-white/6 bg-[#141619] px-3 py-2 text-[13px] text-zinc-200">
              <span>Cycle focus across landmarks / Switch workspaces</span>
              <kbd className="rounded border border-white/12 bg-[#1c1e22] px-2 py-0.5 font-mono text-[11px] text-zinc-400">
                F6 · ⌘1–9
              </kbd>
            </div>
          </div>
        </div>

        <DialogFooter>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={onResetShortcuts}
          >
            <RotateCcwIcon size={13} aria-hidden="true" />
            Reset Defaults
          </Button>
          <DialogClose className={buttonVariants({ variant: "primary", size: "sm" })}>
            Done
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
