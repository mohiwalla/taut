import { formatShortcut } from "@ui-sdk/react/shortcuts";

export type ShortcutActionId =
  | "quick_switcher"
  | "search_workspace"
  | "search_channel"
  | "prev_channel"
  | "next_channel"
  | "prev_unread"
  | "next_unread"
  | "history_back"
  | "history_forward"
  | "toggle_sidebar"
  | "toggle_drawer"
  | "toggle_threads"
  | "toggle_huddles"
  | "toggle_activity"
  | "toggle_later"
  | "toggle_dms"
  | "show_shortcuts";

export interface ShortcutDefinition {
  id: ShortcutActionId;
  label: string;
  category: "Navigation" | "Views" | "Workspace";
  defaultKeys: string;
}

export const SHORTCUT_DEFINITIONS: ShortcutDefinition[] = [
  {
    id: "quick_switcher",
    label: "Quick Switcher (channels, DMs, actions)",
    category: "Navigation",
    defaultKeys: "mod+k",
  },
  {
    id: "search_workspace",
    label: "Search workspace (Local FTS5)",
    category: "Navigation",
    defaultKeys: "mod+g",
  },
  {
    id: "search_channel",
    label: "Search in current channel",
    category: "Navigation",
    defaultKeys: "mod+f",
  },
  {
    id: "prev_channel",
    label: "Previous channel in tree",
    category: "Navigation",
    defaultKeys: "alt+arrowup",
  },
  {
    id: "next_channel",
    label: "Next channel in tree",
    category: "Navigation",
    defaultKeys: "alt+arrowdown",
  },
  {
    id: "prev_unread",
    label: "Previous unread channel",
    category: "Navigation",
    defaultKeys: "alt+shift+arrowup",
  },
  {
    id: "next_unread",
    label: "Next unread channel",
    category: "Navigation",
    defaultKeys: "alt+shift+arrowdown",
  },
  {
    id: "history_back",
    label: "Navigate back in channel history",
    category: "Navigation",
    defaultKeys: "mod+[",
  },
  {
    id: "history_forward",
    label: "Navigate forward in channel history",
    category: "Navigation",
    defaultKeys: "mod+]",
  },
  {
    id: "toggle_threads",
    label: "Toggle Threads",
    category: "Views",
    defaultKeys: "mod+shift+t",
  },
  {
    id: "toggle_dms",
    label: "Open Direct Messages",
    category: "Views",
    defaultKeys: "mod+shift+k",
  },
  {
    id: "toggle_activity",
    label: "Open Activity",
    category: "Views",
    defaultKeys: "mod+shift+a",
  },
  {
    id: "toggle_later",
    label: "Open Later",
    category: "Views",
    defaultKeys: "mod+shift+s",
  },
  {
    id: "toggle_huddles",
    label: "Toggle Huddles",
    category: "Views",
    defaultKeys: "mod+shift+h",
  },
  {
    id: "toggle_sidebar",
    label: "Toggle left sidebar",
    category: "Workspace",
    defaultKeys: "mod+shift+d",
  },
  {
    id: "toggle_drawer",
    label: "Toggle right drawer (Thread / Customizer)",
    category: "Workspace",
    defaultKeys: "mod+.",
  },
  {
    id: "show_shortcuts",
    label: "Keyboard shortcuts & remapping",
    category: "Workspace",
    defaultKeys: "mod+/",
  },
];

export type ShortcutMap = Record<ShortcutActionId, string>;

const STORAGE_KEY = "taut:shortcuts:v1";

export function defaultShortcutMap(): ShortcutMap {
  const map = {} as ShortcutMap;
  for (const def of SHORTCUT_DEFINITIONS) {
    map[def.id] = def.defaultKeys;
  }
  return map;
}

export function loadShortcutMap(): ShortcutMap {
  const base = defaultShortcutMap();
  if (typeof window === "undefined") return base;
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return base;
    const parsed = JSON.parse(raw) as Partial<ShortcutMap>;
    return { ...base, ...parsed };
  } catch {
    return base;
  }
}

export function saveShortcutMap(map: ShortcutMap): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(map));
  } catch {
    // ignore storage errors
  }
}

export function keyboardEventToCombo(e: KeyboardEvent): string | null {
  const ignored = new Set(["Meta", "Control", "Alt", "Shift", "CapsLock", "Tab"]);
  if (ignored.has(e.key)) return null;

  const parts: string[] = [];
  if (e.metaKey || e.ctrlKey) parts.push("mod");
  if (e.altKey) parts.push("alt");
  if (e.shiftKey) parts.push("shift");

  const key = e.key === " " ? "space" : e.key.toLowerCase();
  parts.push(key);
  return parts.join("+");
}

export function displayShortcut(keys: string): string {
  try {
    return formatShortcut(keys);
  } catch {
    return keys;
  }
}
