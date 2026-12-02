import type { Workspace, WorkspaceId } from "@taut/transport";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@ui-sdk/react/popover";
import { CheckIcon, PlusIcon } from "lucide-react";
import * as React from "react";

export function workspaceInitials(name: string): string {
  const words = name.trim().split(/\s+/);
  if (words.length >= 2) {
    return `${words[0]?.[0] ?? ""}${words[1]?.[0] ?? ""}`.toUpperCase();
  }
  return name.slice(0, 2).toUpperCase() || "WS";
}

export interface WorkspaceSwitcherPopoverProps {
  workspaces: Workspace[];
  activeWorkspaceId: WorkspaceId | null;
  onSelectWorkspace: (workspaceId: WorkspaceId) => void;
  onOpenConnectServer: () => void;
  triggerClassName?: string;
  triggerAriaLabel: string;
  triggerTitle?: string;
  side?: "right" | "bottom";
  align?: "start" | "center" | "end";
  children: React.ReactNode;
}

export function WorkspaceSwitcherPopover({
  workspaces,
  activeWorkspaceId,
  onSelectWorkspace,
  onOpenConnectServer,
  triggerClassName,
  triggerAriaLabel,
  triggerTitle,
  side = "right",
  align = "start",
  children,
}: WorkspaceSwitcherPopoverProps) {
  const [open, setOpen] = React.useState(false);

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        className={triggerClassName}
        aria-label={triggerAriaLabel}
        title={triggerTitle}
      >
        {children}
      </PopoverTrigger>
      <PopoverContent
        side={side}
        align={align}
        sideOffset={8}
        className="z-[70] w-68 rounded-xl border border-white/12 bg-[#1e2024] p-1.5 text-zinc-100 shadow-2xl shadow-black/70 focus:outline-none"
      >
        <div className="px-2.5 py-1.5 text-[11px] font-semibold uppercase tracking-wider text-zinc-500">
          Workspaces
        </div>
        <div className="space-y-0.5">
          {workspaces.map((ws, idx) => {
            const active = ws.id === activeWorkspaceId;
            return (
              <button
                key={ws.id}
                type="button"
                aria-current={active ? "true" : undefined}
                onClick={() => {
                  onSelectWorkspace(ws.id);
                  setOpen(false);
                }}
                className="flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-2 py-2 text-left transition-colors hover:bg-white/8"
              >
                <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-white/12 bg-[#2b2e34] text-xs font-bold text-zinc-100">
                  {workspaceInitials(ws.name)}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[13px] font-semibold text-zinc-100">
                    {ws.name}
                  </span>
                  <span className="block truncate text-[11px] text-zinc-400">
                    {ws.server_url}
                  </span>
                </span>
                {active ? (
                  <CheckIcon
                    size={14}
                    className="shrink-0 text-emerald-400"
                    aria-hidden="true"
                  />
                ) : idx < 9 ? (
                  <kbd className="rounded border border-white/10 bg-black/25 px-1.5 py-0.5 font-mono text-[10px] text-zinc-400">
                    ⌘{idx + 1}
                  </kbd>
                ) : null}
              </button>
            );
          })}
        </div>

        <div className="mt-1.5 border-t border-white/8 pt-1.5">
          <button
            type="button"
            onClick={() => {
              setOpen(false);
              onOpenConnectServer();
            }}
            className="flex w-full cursor-pointer items-center gap-2 rounded-lg px-2.5 py-2 text-left text-[13px] text-zinc-300 transition-colors hover:bg-white/8 hover:text-white"
          >
            <PlusIcon size={14} aria-hidden="true" />
            <span>Add a workspace or server…</span>
          </button>
        </div>
      </PopoverContent>
    </Popover>
  );
}
