import type { Channel, ChannelId, MessageBlock } from "@taut/transport";
import type { TreeItemData } from "@ui-sdk/react/tree";

export interface ChannelTreeNode {
  channel: Channel;
  depth: number;
  children: ChannelTreeNode[];
}

/**
 * Builds an arbitrary-depth forest of non-DM channels ordered by name/path.
 */
export function buildChannelTree(channels: Channel[]): ChannelTreeNode[] {
  const regular = channels.filter((c) => !c.is_dm && !c.archived_at);
  const byId = new Map<ChannelId, Channel>();
  for (const ch of regular) {
    byId.set(ch.id, ch);
  }

  const childrenMap = new Map<ChannelId | null, Channel[]>();
  for (const ch of regular) {
    const parentKey =
      ch.parent_id && byId.has(ch.parent_id) ? ch.parent_id : null;
    const list = childrenMap.get(parentKey) ?? [];
    list.push(ch);
    childrenMap.set(parentKey, list);
  }

  const sortChannels = (list: Channel[]) =>
    [...list].sort((a, b) => {
      if (a.slug === "general" && b.slug !== "general") return -1;
      if (b.slug === "general" && a.slug !== "general") return 1;
      return a.name.localeCompare(b.name);
    });

  const buildNodes = (
    parentId: ChannelId | null,
    depth: number,
  ): ChannelTreeNode[] => {
    const kids = sortChannels(childrenMap.get(parentId) ?? []);
    return kids.map((channel) => ({
      channel,
      depth,
      children: buildNodes(channel.id, depth + 1),
    }));
  };

  return buildNodes(null, 0);
}

/**
 * Converts our channel tree to `@ui-sdk/react/tree` `TreeItemData[]` so keyboard nav,
 * typeahead, and controllers know the entire hierarchy even for collapsed branches.
 */
export function toTreeItemData(nodes: ChannelTreeNode[]): TreeItemData[] {
  return nodes.map((node) => ({
    value: node.channel.id,
    label: node.channel.name,
    ...(node.children.length > 0
      ? { children: toTreeItemData(node.children) }
      : {}),
  }));
}

/**
 * Flattens channels in visual tree order for Alt+Up/Down navigation.
 */
export function flattenChannelTree(nodes: ChannelTreeNode[]): Channel[] {
  const out: Channel[] = [];
  const visit = (list: ChannelTreeNode[]) => {
    for (const n of list) {
      out.push(n.channel);
      if (n.children.length > 0) visit(n.children);
    }
  };
  visit(nodes);
  return out;
}

/**
 * Returns the full nested breadcrumb segments for a channel (e.g. ["#engineering", "#backend", "#sync"]).
 */
export function getChannelBreadcrumb(
  channel: Channel | null,
  allChannels: Channel[],
): Channel[] {
  if (!channel) return [];
  if (channel.is_dm) return [channel];
  const byId = new Map<ChannelId, Channel>(allChannels.map((c) => [c.id, c]));
  const chain: Channel[] = [];
  let cursor: Channel | undefined = channel;
  const seen = new Set<ChannelId>();
  while (cursor && !seen.has(cursor.id)) {
    seen.add(cursor.id);
    chain.unshift(cursor);
    cursor = cursor.parent_id ? byId.get(cursor.parent_id) : undefined;
  }
  return chain;
}

/**
 * Formats a channel path as `#engineering / #backend / #sync`.
 */
export function formatChannelBreadcrumb(
  channel: Channel | null,
  allChannels: Channel[],
): string {
  if (!channel) return "";
  if (channel.is_dm) return channel.name;
  const chain = getChannelBreadcrumb(channel, allChannels);
  return chain.map((c) => `#${c.name}`).join(" / ");
}

/**
 * Counts descendant subchannels of a given channel.
 */
export function countDescendants(
  channel: Channel,
  allChannels: Channel[],
): number {
  const prefix = `${channel.path}.`;
  return allChannels.filter(
    (c) => !c.is_dm && c.id !== channel.id && c.path.startsWith(prefix),
  ).length;
}

/**
 * Extracts editable plain/markdown text from a message's blocks.
 */
export function extractMarkdownText(blocks: MessageBlock[]): string {
  return blocks
    .filter((b): b is Extract<MessageBlock, { type: "markdown" }> => b.type === "markdown")
    .map((b) => b.text)
    .join("\n\n");
}

/**
 * Formats byte counts cleanly for attachment cards.
 */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}
