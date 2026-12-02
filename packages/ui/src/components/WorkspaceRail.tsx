import type { Principal, Workspace, WorkspaceId } from "@taut/transport";
import {
  BellIcon,
  BookmarkIcon,
  HomeIcon,
  MessagesSquareIcon,
  PlusIcon,
  SparklesIcon,
} from "lucide-react";
import type { SidebarNavSection } from "./Sidebar";

export interface WorkspaceRailProps {
  workspaces: Workspace[];
  activeWorkspaceId: WorkspaceId | null;
  currentPrincipal?: Principal | null;
  activeNav: SidebarNavSection;
  transportKind: "tauri" | "http" | "mock";
  onSelectWorkspace: (workspaceId: WorkspaceId) => void;
  onSelectNav: (nav: SidebarNavSection) => void;
  onOpenConnectServer: () => void;
}

function workspaceInitials(name: string): string {
  const words = name.trim().split(/\s+/);
  if (words.length >= 2) {
    return `${words[0]?.[0] ?? ""}${words[1]?.[0] ?? ""}`.toUpperCase();
  }
  return name.slice(0, 2).toUpperCase() || "WS";
}

export function WorkspaceRail({
  workspaces,
  activeWorkspaceId,
  currentPrincipal,
  activeNav,
  transportKind,
  onSelectWorkspace,
  onSelectNav,
  onOpenConnectServer,
}: WorkspaceRailProps) {
  const meInitials = currentPrincipal?.display_name
    ? currentPrincipal.display_name
        .split(/\s+/)
        .slice(0, 2)
        .map((s) => s[0]?.toUpperCase() ?? "")
        .join("")
    : "U";

  return (
    <nav className="taut-rail" aria-label="Workspaces">
      <div className="taut-rail-top">
        <div className="taut-rail-ws-list">
          {workspaces.map((ws) => {
            const active = ws.id === activeWorkspaceId;
            return (
              <button
                key={ws.id}
                type="button"
                className={`taut-rail-btn${active ? " taut-rail-btn-active" : ""}`}
                aria-label={`Workspace ${ws.name}`}
                aria-current={active ? "true" : undefined}
                title={`${ws.name} (${ws.server_url})`}
                onClick={() => onSelectWorkspace(ws.id)}
              >
                <span>{workspaceInitials(ws.name)}</span>
              </button>
            );
          })}
        </div>

        <div className="taut-rail-tabs" role="tablist" aria-label="App sections">
          <button
            type="button"
            role="tab"
            aria-selected={activeNav === "channel"}
            className={`taut-rail-tab${activeNav === "channel" ? " taut-rail-tab-active" : ""}`}
            onClick={() => onSelectNav("channel")}
          >
            <span className="taut-rail-tab-icon">
              <HomeIcon size={18} aria-hidden="true" />
            </span>
            <span className="taut-rail-tab-label">Home</span>
          </button>

          <button
            type="button"
            role="tab"
            aria-selected={activeNav === "dms"}
            className={`taut-rail-tab${activeNav === "dms" ? " taut-rail-tab-active" : ""}`}
            onClick={() => onSelectNav("dms")}
          >
            <span className="taut-rail-tab-icon">
              <MessagesSquareIcon size={18} aria-hidden="true" />
            </span>
            <span className="taut-rail-tab-label">DMs</span>
          </button>

          <button
            type="button"
            role="tab"
            aria-selected={activeNav === "activity"}
            className={`taut-rail-tab${activeNav === "activity" ? " taut-rail-tab-active" : ""}`}
            onClick={() => onSelectNav("activity")}
          >
            <span className="taut-rail-tab-icon">
              <BellIcon size={18} aria-hidden="true" />
            </span>
            <span className="taut-rail-tab-label">Activity</span>
          </button>

          <button
            type="button"
            role="tab"
            aria-selected={activeNav === "later"}
            className={`taut-rail-tab${activeNav === "later" ? " taut-rail-tab-active" : ""}`}
            onClick={() => onSelectNav("later")}
          >
            <span className="taut-rail-tab-icon">
              <BookmarkIcon size={18} aria-hidden="true" />
            </span>
            <span className="taut-rail-tab-label">Later</span>
          </button>

          <button
            type="button"
            role="tab"
            aria-selected={activeNav === "agents"}
            className={`taut-rail-tab${activeNav === "agents" ? " taut-rail-tab-active" : ""}`}
            onClick={() => onSelectNav("agents")}
          >
            <span className="taut-rail-tab-icon">
              <SparklesIcon size={18} aria-hidden="true" />
            </span>
            <span className="taut-rail-tab-label">Agents</span>
          </button>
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
