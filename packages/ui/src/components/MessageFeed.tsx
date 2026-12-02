import type {
  AgentRunId,
  Message,
  MessageBlock,
  MessageId,
  Principal,
  PrincipalId,
} from "@taut/transport";
import { createStickToBottom, createVirtualizer } from "@ui-sdk/core";
import { Button } from "@ui-sdk/react/button";
import { ArrowDownIcon } from "lucide-react";
import * as React from "react";
import { MessageItem } from "./MessageItem";

export interface MessageFeedProps {
  messages: Message[];
  channelName?: string;
  channelTopic?: string | null;
  principalsById: Map<PrincipalId, Principal>;
  currentPrincipalId: PrincipalId;
  editingMessageId: MessageId | null;
  emptyTitle?: string;
  emptySubtitle?: string;
  feedRef?: React.RefObject<HTMLDivElement | null>;
  onFocusComposer?: () => void;
  onStartEdit: (messageId: MessageId) => void;
  onCancelEdit: () => void;
  onSaveEdit: (
    messageId: MessageId,
    nextBlocks: MessageBlock[],
  ) => Promise<void> | void;
  onDelete: (messageId: MessageId) => Promise<void> | void;
  onToggleReaction: (
    messageId: MessageId,
    emoji: string,
  ) => Promise<void> | void;
  onOpenThread?: (message: Message) => void;
  onDecideApproval?: (
    runId: AgentRunId,
    approvalId: string,
    approved: boolean,
  ) => Promise<void> | void;
  onOpenCanvas?: (canvasId: string, title: string) => void;
  onJoinHuddle?: (huddleId: string) => void;
}

/**
 * Virtualized message feed with `@ui-sdk/core` `createVirtualizer`,
 * `createStickToBottom`, roving message focus (`ArrowUp`/`ArrowDown`/`Home`/`End`),
 * and focus recovery after deleting a message.
 */
export function MessageFeed({
  messages,
  channelName,
  channelTopic,
  principalsById,
  currentPrincipalId,
  editingMessageId,
  emptyTitle = "No messages yet",
  emptySubtitle = "Start the conversation or mention @codex / @t3code to run a local agent.",
  feedRef,
  onFocusComposer,
  onStartEdit,
  onCancelEdit,
  onSaveEdit,
  onDelete,
  onToggleReaction,
  onOpenThread,
  onDecideApproval,
  onOpenCanvas,
  onJoinHuddle,
}: MessageFeedProps) {
  const internalRef = React.useRef<HTMLDivElement | null>(null);
  const scrollerRef = feedRef ?? internalRef;
  const messagesRef = React.useRef(messages);
  messagesRef.current = messages;

  const rowRefs = React.useRef<Map<MessageId, HTMLElement>>(new Map());
  const [focusedIndex, setFocusedIndex] = React.useState(0);

  React.useEffect(() => {
    if (messages.length === 0) {
      setFocusedIndex(0);
    } else if (focusedIndex >= messages.length) {
      setFocusedIndex(messages.length - 1);
    }
  }, [messages.length, focusedIndex]);

  const editingIndex = React.useMemo(
    () =>
      editingMessageId
        ? messages.findIndex((m) => m.id === editingMessageId)
        : -1,
    [messages, editingMessageId],
  );
  const editingIndexRef = React.useRef(editingIndex);
  editingIndexRef.current = editingIndex;

  const [viewportHeight, setViewportHeight] = React.useState(0);
  const [, setTick] = React.useState(0);

  const virtualizer = React.useMemo(
    () =>
      createVirtualizer({
        count: () => messagesRef.current.length,
        estimate: () => 88,
        key: (index) => messagesRef.current[index]?.id ?? String(index),
        overscan: 6,
        keep: () =>
          editingIndexRef.current >= 0 ? [editingIndexRef.current] : [],
      }),
    [],
  );

  const stick = React.useMemo(
    () =>
      createStickToBottom({
        threshold: 36,
        initial: true,
        onChange: () => setTick((t) => t + 1),
      }),
    [],
  );

  React.useEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    setViewportHeight(el.clientHeight);
    const disconnectVirt = virtualizer.connect(el);
    const disconnectStick = stick.connect(el);
    const unsubVirt = virtualizer.subscribe(() => setTick((t) => t + 1));

    const ro = new ResizeObserver(() => {
      setViewportHeight(el.clientHeight);
      virtualizer.refresh();
    });
    ro.observe(el);

    return () => {
      ro.disconnect();
      unsubVirt();
      disconnectStick();
      disconnectVirt();
    };
  }, [virtualizer, stick, scrollerRef]);

  React.useEffect(() => {
    virtualizer.refresh();
    const el = scrollerRef.current;
    if (
      stick.get().following &&
      el &&
      viewportHeight > 0 &&
      el.scrollHeight > el.clientHeight
    ) {
      stick.scrollToBottom({ behavior: "auto" });
    }
  }, [messages, virtualizer, stick, viewportHeight, scrollerRef]);

  const focusRowAt = React.useCallback((idx: number) => {
    const list = messagesRef.current;
    const clamped = Math.max(0, Math.min(list.length - 1, idx));
    setFocusedIndex(clamped);
    const targetMsg = list[clamped];
    if (targetMsg) {
      requestAnimationFrame(() => {
        rowRefs.current.get(targetMsg.id)?.focus();
      });
    }
  }, []);

  const handleDeleteWithFocusRecovery = React.useCallback(
    async (messageId: MessageId) => {
      const list = messagesRef.current;
      const idx = list.findIndex((m) => m.id === messageId);
      const nextTarget =
        list[idx + 1]?.id ?? list[idx - 1]?.id ?? null;
      await onDelete(messageId);
      requestAnimationFrame(() => {
        if (nextTarget && rowRefs.current.get(nextTarget)) {
          rowRefs.current.get(nextTarget)?.focus();
        } else {
          onFocusComposer?.();
        }
      });
    },
    [onDelete, onFocusComposer],
  );

  const virtualItems = virtualizer.items();
  const useVirtualized =
    messages.length > 40 && viewportHeight > 0 && virtualItems.length > 0;
  const stickState = stick.get();

  const renderMessage = (message: Message, index: number) => (
    <MessageItem
      key={message.id}
      message={message}
      author={principalsById.get(message.author_id)}
      currentPrincipalId={currentPrincipalId}
      principalsById={principalsById}
      isEditing={editingMessageId === message.id}
      tabIndex={index === focusedIndex ? 0 : -1}
      rowRef={(el) => {
        if (el) {
          rowRefs.current.set(message.id, el);
        } else {
          rowRefs.current.delete(message.id);
        }
      }}
      onRowFocus={() => setFocusedIndex(index)}
      onRowKeyDown={(e) => {
        if (e.target !== e.currentTarget) return;
        if (e.key === "ArrowDown") {
          e.preventDefault();
          if (index < messages.length - 1) {
            focusRowAt(index + 1);
          } else {
            onFocusComposer?.();
          }
        } else if (e.key === "ArrowUp") {
          e.preventDefault();
          focusRowAt(index - 1);
        } else if (e.key === "Home") {
          e.preventDefault();
          focusRowAt(0);
        } else if (e.key === "End") {
          e.preventDefault();
          focusRowAt(messages.length - 1);
        }
      }}
      onStartEdit={onStartEdit}
      onCancelEdit={onCancelEdit}
      onSaveEdit={onSaveEdit}
      onDelete={handleDeleteWithFocusRecovery}
      onToggleReaction={onToggleReaction}
      onOpenThread={onOpenThread}
      onDecideApproval={onDecideApproval}
      onOpenCanvas={onOpenCanvas}
      onJoinHuddle={onJoinHuddle}
    />
  );

  return (
    <div className="taut-feed-wrap">
      <div
        ref={scrollerRef}
        className="taut-feed-scroller"
        role="log"
        aria-label="Messages"
        aria-live="polite"
      >
        {messages.length === 0 ? (
          <div className="flex flex-col justify-end min-h-full px-6 pb-6 pt-16">
            <div className="max-w-xl space-y-1.5">
              <h3 className="text-xl font-bold tracking-tight text-zinc-100">
                {channelName ? `Welcome to ${channelName}` : emptyTitle}
              </h3>
              <p className="text-sm leading-relaxed text-zinc-400">
                {channelTopic || emptySubtitle}
              </p>
            </div>
          </div>
        ) : useVirtualized ? (
          <div
            className="taut-feed-virtual-inner"
            style={{ height: `${virtualizer.size()}px` }}
          >
            {virtualItems.map((vItem) => {
              const msg = messages[vItem.index];
              if (!msg) return null;
              return (
                <div
                  key={vItem.key}
                  className="taut-feed-virtual-row"
                  style={{ transform: `translateY(${vItem.start}px)` }}
                  ref={(el) => {
                    virtualizer.measure(vItem.index, el);
                  }}
                >
                  {renderMessage(msg, vItem.index)}
                </div>
              );
            })}
          </div>
        ) : (
          <div className="taut-feed-flow">
            <div className="taut-date-divider">
              <span className="taut-date-pill">Today</span>
            </div>
            {messages.map((msg, i) => renderMessage(msg, i))}
          </div>
        )}
      </div>

      {useVirtualized && !stickState.following && (
        <Button
          className="taut-jump-latest"
          onClick={() => stick.scrollToBottom({ behavior: "smooth" })}
        >
          <ArrowDownIcon size={14} aria-hidden="true" />
          {stickState.unseen ? "New messages" : "Jump to latest"}
        </Button>
      )}
    </div>
  );
}
