import { createAgent, type AgentAction } from "@ui-sdk/react/agent";
import { createHistory } from "@ui-sdk/react/history";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

export type TautUiActionName =
  | "switchChannel"
  | "openSearch"
  | "setThemeToken"
  | "setSidebarWidth"
  | "toggleCustomizer";

export interface TautUiActionRecord {
  id: string;
  action: TautUiActionName;
  label: string;
  undo: () => void;
  redo: () => void;
  timestamp: string;
}

export interface TautUiAgentHandlers {
  getCurrentChannelId: () => string | null;
  switchChannel: (channelId: string) => void;
  openSearch: (initialQuery?: string) => void;
  closeSearch: () => void;
  getThemeToken: (token: string) => string;
  setThemeToken: (token: string, value: string) => void;
  getSidebarWidth: () => number;
  setSidebarWidth: (width: number) => void;
  isCustomizerOpen: () => boolean;
  setCustomizerOpen: (open: boolean) => void;
  allowAction?: (action: TautUiActionName, args: unknown[]) => boolean;
}

export interface TautUiAgentBridge {
  /** Underlying `@ui-sdk/react/agent` instance inspecting mounted ui-sdk components. */
  sdkAgent: ReturnType<typeof createAgent>;
  /** Underlying `@ui-sdk/react/history` tracker recording ui-sdk component changes. */
  sdkHistory: ReturnType<typeof createHistory>;
  /** Safe domain UI actions exposed to local/paired agents with undo/redo history. */
  actions: {
    switchChannel: (channelId: string) => boolean;
    openSearch: (initialQuery?: string) => boolean;
    setThemeToken: (token: string, value: string) => boolean;
    setSidebarWidth: (width: number) => boolean;
    toggleCustomizer: (open?: boolean) => boolean;
  };
  /** Undo the last recorded agent/UI action. */
  undo: () => Promise<boolean>;
  /** Redo the last undone agent/UI action. */
  redo: () => boolean;
  canUndo: boolean;
  canRedo: boolean;
  historyCount: number;
  lastActionLabel: string | null;
}

declare global {
  interface Window {
    __tautUiAgent?: TautUiAgentBridge;
  }
}

/**
 * Integrates `@ui-sdk/react/agent` (`createAgent`) and `@ui-sdk/react/history` (`createHistory`)
 * with safe, permission-gated Taut shell actions (`switchChannel`, `openSearch`,
 * `setThemeToken`, `setSidebarWidth`, `toggleCustomizer`) backed by undo/redo history.
 */
export function useTautUiAgent(
  handlers: TautUiAgentHandlers,
  scopeRef?: React.RefObject<HTMLElement | null>,
): TautUiAgentBridge {
  const handlersRef = useRef(handlers);
  handlersRef.current = handlers;

  const undoStackRef = useRef<TautUiActionRecord[]>([]);
  const redoStackRef = useRef<TautUiActionRecord[]>([]);
  const [, bump] = useState(0);

  const sdkAgent = useMemo(
    () =>
      createAgent({
        allow: (step: AgentAction) => {
          // Enforce explicit approval for destructive or confirm-tagged controls.
          if (step.confirm) return false;
          return true;
        },
      }),
    [],
  );

  const sdkHistory = useMemo(
    () =>
      createHistory(sdkAgent, {
        within: () => scopeRef?.current ?? undefined,
      }),
    [sdkAgent, scopeRef],
  );

  useEffect(() => {
    const unsub = sdkHistory.subscribe(() => {
      bump((n) => n + 1);
    });
    return () => {
      unsub();
      sdkHistory.destroy();
    };
  }, [sdkHistory]);

  const record = useCallback((entry: Omit<TautUiActionRecord, "id" | "timestamp">) => {
    const item: TautUiActionRecord = {
      ...entry,
      id: `ui_act_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
      timestamp: new Date().toISOString(),
    };
    undoStackRef.current = [...undoStackRef.current.slice(-49), item];
    redoStackRef.current = [];
    bump((n) => n + 1);
  }, []);

  const canRun = useCallback((action: TautUiActionName, args: unknown[]) => {
    const gate = handlersRef.current.allowAction;
    return gate ? gate(action, args) : true;
  }, []);

  const actions = useMemo(
    () => ({
      switchChannel(channelId: string): boolean {
        if (!canRun("switchChannel", [channelId])) return false;
        const prev = handlersRef.current.getCurrentChannelId();
        handlersRef.current.switchChannel(channelId);
        record({
          action: "switchChannel",
          label: `Switch channel to ${channelId}`,
          undo: () => {
            if (prev) handlersRef.current.switchChannel(prev);
          },
          redo: () => handlersRef.current.switchChannel(channelId),
        });
        return true;
      },

      openSearch(initialQuery?: string): boolean {
        if (!canRun("openSearch", [initialQuery])) return false;
        handlersRef.current.openSearch(initialQuery);
        record({
          action: "openSearch",
          label: initialQuery ? `Search "${initialQuery}"` : "Open search",
          undo: () => handlersRef.current.closeSearch(),
          redo: () => handlersRef.current.openSearch(initialQuery),
        });
        return true;
      },

      setThemeToken(token: string, value: string): boolean {
        if (!token.startsWith("--taut-")) return false;
        if (!canRun("setThemeToken", [token, value])) return false;
        const prev = handlersRef.current.getThemeToken(token);
        handlersRef.current.setThemeToken(token, value);
        record({
          action: "setThemeToken",
          label: `Set ${token} to ${value}`,
          undo: () => handlersRef.current.setThemeToken(token, prev),
          redo: () => handlersRef.current.setThemeToken(token, value),
        });
        return true;
      },

      setSidebarWidth(width: number): boolean {
        const clamped = Math.max(200, Math.min(420, Math.round(width)));
        if (!canRun("setSidebarWidth", [clamped])) return false;
        const prev = handlersRef.current.getSidebarWidth();
        handlersRef.current.setSidebarWidth(clamped);
        record({
          action: "setSidebarWidth",
          label: `Resize sidebar to ${clamped}px`,
          undo: () => handlersRef.current.setSidebarWidth(prev),
          redo: () => handlersRef.current.setSidebarWidth(clamped),
        });
        return true;
      },

      toggleCustomizer(open?: boolean): boolean {
        const prev = handlersRef.current.isCustomizerOpen();
        const next = typeof open === "boolean" ? open : !prev;
        if (!canRun("toggleCustomizer", [next])) return false;
        handlersRef.current.setCustomizerOpen(next);
        record({
          action: "toggleCustomizer",
          label: next ? "Open UI Customizer" : "Close UI Customizer",
          undo: () => handlersRef.current.setCustomizerOpen(prev),
          redo: () => handlersRef.current.setCustomizerOpen(next),
        });
        return true;
      },
    }),
    [canRun, record],
  );

  const undo = useCallback(async (): Promise<boolean> => {
    const stack = undoStackRef.current;
    if (stack.length > 0) {
      const last = stack[stack.length - 1]!;
      undoStackRef.current = stack.slice(0, -1);
      last.undo();
      redoStackRef.current = [...redoStackRef.current, last];
      bump((n) => n + 1);
      return true;
    }
    const pos = sdkHistory.position();
    if (pos > 0) {
      await sdkHistory.seek(pos - 1);
      bump((n) => n + 1);
      return true;
    }
    return false;
  }, [sdkHistory]);

  const redo = useCallback((): boolean => {
    const stack = redoStackRef.current;
    if (stack.length === 0) return false;
    const next = stack[stack.length - 1]!;
    redoStackRef.current = stack.slice(0, -1);
    next.redo();
    undoStackRef.current = [...undoStackRef.current, next];
    bump((n) => n + 1);
    return true;
  }, []);

  const bridge: TautUiAgentBridge = useMemo(
    () => ({
      sdkAgent,
      sdkHistory,
      actions,
      undo,
      redo,
      canUndo: undoStackRef.current.length > 0 || sdkHistory.position() > 0,
      canRedo: redoStackRef.current.length > 0,
      historyCount: undoStackRef.current.length + sdkHistory.position(),
      lastActionLabel:
        undoStackRef.current[undoStackRef.current.length - 1]?.label ?? null,
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [sdkAgent, sdkHistory, actions, undo, redo, undoStackRef.current.length, redoStackRef.current.length],
  );

  useEffect(() => {
    if (typeof window !== "undefined") {
      window.__tautUiAgent = bridge;
    }
    return () => {
      if (typeof window !== "undefined" && window.__tautUiAgent === bridge) {
        delete window.__tautUiAgent;
      }
    };
  }, [bridge]);

  return bridge;
}
