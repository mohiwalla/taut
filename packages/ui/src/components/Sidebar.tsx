import type {
  AgentConfig,
  Channel,
  ChannelId,
  Principal,
  Workspace,
} from "@taut/transport";
import {
  Tree,
  TreeGroup,
  TreeItem,
  TreeItemIndicator,
  TreeItemLabel,
} from "@ui-sdk/react/tree";
import {
  BellIcon,
  BookmarkIcon,
  BotIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  FileTextIcon,
  HashIcon,
  HeadphonesIcon,
  ListFilterIcon,
  LockIcon,
  MessageSquareTextIcon,
  PaletteIcon,
  PlusIcon,
  SendIcon,
  SquarePenIcon,
  Trash2Icon,
} from "lucide-react";
import * as React from "react";
import { type ChannelTreeNode, toTreeItemData } from "../utils/channels";

export type SidebarNavSection =
  | "channel"
  | "threads"
  | "dms"
  | "activity"
  | "later"
  | "drafts"
  | "canvases"
  | "huddles"
  | "agents";

export interface SidebarProps {
  workspace: Workspace | null;
  width: number;
  channelTree: ChannelTreeNode[];
  dmChannels: Channel[];
  principals: Principal[];
  agentConfigs: AgentConfig[];
  activeChannelId: ChannelId | null;
  activeNav: SidebarNavSection;
  expandedChannelIds: string[];
  onExpandedChange: (ids: string[]) => void;
  onSelectChannel: (channelId: ChannelId) => void;
  onSelectNav: (nav: SidebarNavSection) => void;
  onOpenQuickSwitcher: () => void;
  onOpenSearch: () => void;
  onToggleCustomizer: () => void;
  onOpenCreateChannel: (parentId: ChannelId | null) => void;
  onOpenDeleteChannel: (channel: Channel) => void;
  onSelectAgentPrincipal: (principal: Principal) => void;
}

const SLACK_NAV_ITEMS: Array<{
  id: Exclude<SidebarNavSection, "channel" | "dms" | "agents">;
  label: string;
  icon: React.ComponentType<{ size?: number; "aria-hidden"?: boolean }>;
}> = [
  { id: "threads", label: "Threads", icon: MessageSquareTextIcon },
  { id: "huddles", label: "Huddles", icon: HeadphonesIcon },
  { id: "drafts", label: "Drafts & Sent", icon: SendIcon },
  { id: "later", label: "Later", icon: BookmarkIcon },
  { id: "canvases", label: "Canvases", icon: FileTextIcon },
  { id: "activity", label: "Activity", icon: BellIcon },
];

function initials(name: string): string {
  return (
    name
      .split(/\s+/)
      .slice(0, 2)
      .map((s) => s[0]?.toUpperCase() ?? "")
      .join("") || "?"
  );
}

function ChannelTreeBranch({
  nodes,
  onOpenCreateChannel,
  onOpenDeleteChannel,
}: {
  nodes: ChannelTreeNode[];
  onOpenCreateChannel: (parentId: ChannelId | null) => void;
  onOpenDeleteChannel: (channel: Channel) => void;
}) {
  return (
    <>
      {nodes.map((node) => {
        const { channel, children } = node;
        const hasChildren = children.length > 0;
        return (
          <TreeItem
            key={channel.id}
            value={channel.id}
            label={channel.name}
            className="taut-tree-item"
          >
            <div className="taut-tree-row">
              <TreeItemLabel className="taut-tree-label">
                {hasChildren ? (
                  <TreeItemIndicator className="taut-tree-indicator">
                    <ChevronRightIcon size={13} aria-hidden="true" />
                  </TreeItemIndicator>
                ) : (
                  <span className="taut-tree-spacer" aria-hidden="true" />
                )}
                {channel.is_private ? (
                  <LockIcon
                    size={13}
                    className="taut-channel-icon"
                    aria-hidden="true"
                  />
                ) : (
                  <HashIcon
                    size={14}
                    className="taut-channel-icon"
                    aria-hidden="true"
                  />
                )}
                <span
                  className={`taut-tree-name${channel.unread_count > 0 ? " taut-tree-name-unread" : ""}`}
                >
                  {channel.name}
                </span>
                {channel.mention_count > 0 ? (
                  <span
                    className="taut-badge-mention"
                    aria-label={`${channel.mention_count} mentions`}
                  >
                    @{channel.mention_count}
                  </span>
                ) : channel.unread_count > 0 ? (
                  <span
                    className="taut-badge-unread"
                    aria-label={`${channel.unread_count} unread`}
                  >
                    {channel.unread_count}
                  </span>
                ) : null}
              </TreeItemLabel>

              <div className="taut-tree-row-actions">
                <button
                  type="button"
                  className="taut-tree-action-btn"
                  title={`Create subchannel under #${channel.name}`}
                  aria-label={`Create subchannel under ${channel.name}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onOpenCreateChannel(channel.id);
                  }}
                >
                  <PlusIcon size={12} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  className="taut-tree-action-btn taut-tree-action-danger"
                  title={`Delete #${channel.name}`}
                  aria-label={`Delete channel ${channel.name}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onOpenDeleteChannel(channel);
                  }}
                >
                  <Trash2Icon size={12} aria-hidden="true" />
                </button>
              </div>
            </div>

            {hasChildren && (
              <TreeGroup className="taut-tree-group">
                <ChannelTreeBranch
                  nodes={children}
                  onOpenCreateChannel={onOpenCreateChannel}
                  onOpenDeleteChannel={onOpenDeleteChannel}
                />
              </TreeGroup>
            )}
          </TreeItem>
        );
      })}
    </>
  );
}

export function Sidebar({
  workspace,
  width,
  channelTree,
  dmChannels,
  principals,
  agentConfigs,
  activeChannelId,
  activeNav,
  expandedChannelIds,
  onExpandedChange,
  onSelectChannel,
  onSelectNav,
  onOpenQuickSwitcher,
  onToggleCustomizer,
  onOpenCreateChannel,
  onOpenDeleteChannel,
  onSelectAgentPrincipal,
}: SidebarProps) {
  const treeItemsData = React.useMemo(
    () => toTreeItemData(channelTree),
    [channelTree],
  );

  const agentPrincipals = React.useMemo(
    () => principals.filter((p) => p.kind === "agent"),
    [principals],
  );

  const agentConfigMap = React.useMemo(
    () => new Map(agentConfigs.map((c) => [c.principal_id, c])),
    [agentConfigs],
  );

  return (
    <aside
      className="taut-sidebar"
      style={{ width: `${width}px`, minWidth: `${width}px` }}
      aria-label="Workspace navigation"
    >
      <div className="taut-sidebar-header">
        <div
          className="taut-ws-identity"
          title={workspace?.server_url ?? "local-first"}
        >
          <h1 className="taut-ws-name">{workspace?.name ?? "Taut"}</h1>
          <ChevronDownIcon
            size={15}
            className="taut-ws-chevron"
            aria-hidden="true"
          />
        </div>
        <div className="taut-sidebar-header-actions">
          <button
            type="button"
            className="taut-icon-btn"
            title="Customize UI"
            aria-label="Customize UI"
            onClick={onToggleCustomizer}
          >
            <PaletteIcon size={15} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="taut-icon-btn"
            title="New channel"
            aria-label="New channel"
            onClick={() => onOpenCreateChannel(null)}
          >
            <SquarePenIcon size={15} aria-hidden="true" />
          </button>
        </div>
      </div>

      <div className="taut-sidebar-quick">
        <button
          type="button"
          className="taut-quick-trigger"
          onClick={onOpenQuickSwitcher}
          aria-label="Quick Switcher"
        >
          <ListFilterIcon size={14} aria-hidden="true" />
          <span>Find a conversation…</span>
        </button>
      </div>

      <div className="taut-sidebar-scroll">
        <div
          className="taut-nav-section"
          role="navigation"
          aria-label="Workspace views"
        >
          {SLACK_NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = activeNav === item.id;
            return (
              <button
                key={item.id}
                type="button"
                className={`taut-nav-item${active ? " taut-nav-item-active" : ""}`}
                aria-current={active ? "page" : undefined}
                onClick={() => onSelectNav(item.id)}
              >
                <Icon size={15} aria-hidden={true} />
                <span>{item.label}</span>
              </button>
            );
          })}
        </div>

        <section className="taut-sidebar-group" aria-label="Channels section">
          <div className="taut-section-header">
            <span className="taut-section-title">Channels</span>
            <button
              type="button"
              className="taut-section-add"
              title="Create channel"
              aria-label="Create channel"
              onClick={() => onOpenCreateChannel(null)}
            >
              <PlusIcon size={14} aria-hidden="true" />
            </button>
          </div>

          <Tree
            aria-label="Channels"
            className="taut-channel-tree"
            items={treeItemsData}
            value={activeNav === "channel" ? activeChannelId : null}
            current={activeNav === "channel" ? activeChannelId : null}
            expanded={expandedChannelIds}
            onExpandedChange={onExpandedChange}
            expandOnPress={false}
            onValueChange={(nextValue) => {
              if (typeof nextValue === "string") {
                onSelectChannel(nextValue);
              }
            }}
            onAction={(value) => {
              onSelectChannel(value);
            }}
          >
            <ChannelTreeBranch
              nodes={channelTree}
              onOpenCreateChannel={onOpenCreateChannel}
              onOpenDeleteChannel={onOpenDeleteChannel}
            />
          </Tree>
        </section>

        <section
          className="taut-sidebar-group"
          aria-label="Direct Messages and Local Agents"
        >
          <div className="taut-section-header">
            <span className="taut-section-title">Direct messages</span>
          </div>

          <div className="taut-dm-list">
            {dmChannels.map((dm) => {
              const active =
                activeNav === "channel" && activeChannelId === dm.id;
              const isAgentDm =
                dm.slug.includes("codex") ||
                dm.name.toLowerCase().includes("agent");
              return (
                <button
                  key={dm.id}
                  type="button"
                  className={`taut-dm-item${active ? " taut-dm-item-active" : ""}`}
                  aria-current={active ? "page" : undefined}
                  onClick={() => onSelectChannel(dm.id)}
                >
                  <span
                    className={`taut-dm-avatar${isAgentDm ? " taut-dm-avatar-agent" : ""}`}
                    aria-hidden="true"
                  >
                    {isAgentDm ? <BotIcon size={12} /> : initials(dm.name)}
                    <span className="taut-dm-avatar-dot" />
                  </span>
                  <span className="taut-dm-name">{dm.name}</span>
                  {isAgentDm && (
                    <span className="taut-agent-badge">AGENT · ACP/MCP</span>
                  )}
                </button>
              );
            })}

            {agentPrincipals.map((agent) => {
              const cfg = agentConfigMap.get(agent.id);
              const protocolLabel =
                cfg?.harness === "t3_code" ? "AGENT · MCP" : "AGENT · ACP/MCP";
              return (
                <button
                  key={agent.id}
                  type="button"
                  className="taut-dm-item"
                  onClick={() => onSelectAgentPrincipal(agent)}
                  title={`${agent.display_name} (${cfg?.model ?? "local paired"})`}
                >
                  <span
                    className="taut-dm-avatar taut-dm-avatar-agent"
                    aria-hidden="true"
                  >
                    <BotIcon size={12} />
                  </span>
                  <span className="taut-dm-name">@{agent.handle}</span>
                  <span className="taut-agent-badge">{protocolLabel}</span>
                </button>
              );
            })}
          </div>
        </section>
      </div>
    </aside>
  );
}
