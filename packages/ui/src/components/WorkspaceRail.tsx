import type { Principal, Workspace, WorkspaceId } from "@taut/transport";
import {
  BellIcon,
  BookmarkIcon,
  HomeIcon,
  MessagesSquareIcon,
  PlusIcon,
  SparklesIcon,
} from "lucide-react";
import * as React from "react";
import type { SidebarNavSection } from "./Sidebar";
import {
  WorkspaceSwitcherPopover,
  workspaceInitials,
} from "./WorkspaceSwitcherPopover";

export interface WorkspaceRailProps {
  workspaces: Workspace[];
  activeWorkspaceId: WorkspaceId | null;
  currentPrincipal?: Principal | null;
  activeNav: SidebarNavSection;
  transportKind: "tauri" | "http" | "mock";
  railRef?: React.RefObject<HTMLElement | null>;
  onSelectWorkspace: (workspaceId: WorkspaceId) => void;
  onSelectNav: (nav: SidebarNavSection) => void;
  onOpenConnectServer: () => void;
}

const RAIL_TABS: Array<{
  nav: SidebarNavSection;
  label: string;
  icon: React.ComponentType<{ size?: number; "aria-hidden"?: boolean }>;
}> = [
  { nav: "channel", label: "Home", icon: HomeIcon },
  { nav: "dms", label: "DMs", icon: MessagesSquareIcon },
  { nav: "activity", label: "Activity", icon: BellIcon },
  { nav: "later", label: "Later", icon: BookmarkIcon },
  { nav: "agents", label: "Agents", icon: SparklesIcon },
];

export function WorkspaceRail({
  workspaces,
  activeWorkspaceId,
  currentPrincipal,
  activeNav,
  transportKind,
  railRef,
  onSelectWorkspace,
  onSelectNav,
  onOpenConnectServer,
}: WorkspaceRailProps) {
  const activeWs =
    workspaces.find((w) => w.id === activeWorkspaceId) ?? workspaces[0] ?? null;

  const tabRefs = React.useRef<Array<HTMLButtonElement | null>>([]);
  const [focusedTabIdx, setFocusedTabIdx] = React.useState(0);

  const meInitials = currentPrincipal?.display_name
    ? currentPrincipal.display_name
        .split(/\s+/)
        .slice(0, 2)
        .map((s) => s[0]?.toUpperCase() ?? "")
        .join("")
    : "U";

  return (
    <nav ref={railRef} className="taut-rail" aria-label="Workspaces">
      <div className="taut-rail-top">
        <WorkspaceSwitcherPopover
          workspaces={workspaces}
          activeWorkspaceId={activeWorkspaceId}
          onSelectWorkspace={onSelectWorkspace}
          onOpenConnectServer={onOpenConnectServer}
          triggerClassName="taut-rail-org-btn"
          triggerAriaLabel={`Switch workspace (${activeWs?.name ?? "Taut"})`}
          triggerTitle={
            activeWs
              ? `${activeWs.name} — click to switch workspaces`
              : "Switch workspace"
          }
          side="right"
          align="start"
        >
          <span>{activeWs ? workspaceInitials(activeWs.name) : "T"}</span>
        </WorkspaceSwitcherPopover>

        <div
          className="taut-rail-tabs"
          role="tablist"
          aria-orientation="vertical"
          aria-label="App sections"
        >
          {RAIL_TABS.map((tab, idx) => {
            const Icon = tab.icon;
            const selected = activeNav === tab.nav;
            return (
              <button
                key={tab.nav}
                ref={(el) => {
                  tabRefs.current[idx] = el;
                }}
                type="button"
                role="tab"
                tabIndex={idx === focusedTabIdx ? 0 : -1}
                aria-selected={selected}
                className={`taut-rail-tab${selected ? " taut-rail-tab-active" : ""}`}
                onFocus={() => setFocusedTabIdx(idx)}
                onClick={() => onSelectNav(tab.nav)}
                onKeyDown={(e) => {
                  if (e.key === "ArrowDown") {
                    e.preventDefault();
                    const next = (idx + 1) % RAIL_TABS.length;
                    setFocusedTabIdx(next);
                    tabRefs.current[next]?.focus();
                  } else if (e.key === "ArrowUp") {
                    e.preventDefault();
                    const prev =
                      (idx - 1 + RAIL_TABS.length) % RAIL_TABS.length;
                    setFocusedTabIdx(prev);
                    tabRefs.current[prev]?.focus();
                  } else if (e.key === "Home") {
                    e.preventDefault();
                    setFocusedTabIdx(0);
                    tabRefs.current[0]?.focus();
                  } else if (e.key === "End") {
                    e.preventDefault();
                    const last = RAIL_TABS.length - 1;
                    setFocusedTabIdx(last);
                    tabRefs.current[last]?.focus();
                  }
                }}
              >
                <span className="taut-rail-tab-icon">
                  <Icon size={18} aria-hidden={true} />
                </span>
                <span className="taut-rail-tab-label">{tab.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      <div className="taut-rail-bottom">
        <button
          type="button"
          className="taut-rail-add"
          aria-label="Connect or add server"
          title="Connect / Add Server"
          onClick={onOpenConnectServer}
        >
          <PlusIcon size={18} aria-hidden="true" />
        </button>

        <div
          className="taut-rail-me"
          title={`${currentPrincipal?.display_name ?? "Member"} · ${transportKind}`}
        >
          <span>{meInitials}</span>
          <span className="taut-rail-me-dot" aria-hidden="true" />
        </div>
      </div>
    </nav>
  );
}
