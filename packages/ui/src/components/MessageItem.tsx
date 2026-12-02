import type {
  AgentRunId,
  Message,
  MessageBlock,
  MessageId,
  Principal,
  PrincipalId,
} from "@taut/transport";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import {
  BotIcon,
  MessageSquareIcon,
  PencilIcon,
  SmilePlusIcon,
  Trash2Icon,
} from "lucide-react";
import * as React from "react";
import { extractMarkdownText, formatTime } from "../utils/channels";
import { EmojiPickerPopover } from "./EmojiPickerPopover";
import { MessageBlocks } from "./MessageBlocks";

export interface MessageItemProps {
  message: Message;
  author: Principal | undefined;
  currentPrincipalId: PrincipalId;
  principalsById: Map<PrincipalId, Principal>;
  isEditing: boolean;
  isThreadView?: boolean;
  tabIndex?: number;
  rowRef?: (el: HTMLElement | null) => void;
  onRowFocus?: () => void;
  onRowKeyDown?: (e: React.KeyboardEvent<HTMLElement>) => void;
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

const QUICK_REACTIONS = ["👍", "⚡", "🚀"];

export function MessageItem({
  message,
  author,
  currentPrincipalId,
  principalsById,
  isEditing,
  isThreadView = false,
  tabIndex,
  rowRef,
  onRowFocus,
  onRowKeyDown,
  onStartEdit,
  onCancelEdit,
  onSaveEdit,
  onDelete,
  onToggleReaction,
  onOpenThread,
  onDecideApproval,
  onOpenCanvas,
  onJoinHuddle,
}: MessageItemProps) {
  const [draft, setDraft] = React.useState(() =>
    extractMarkdownText(message.blocks),
  );
  const [emojiPickerOpen, setEmojiPickerOpen] = React.useState(false);
  const editRef = React.useRef<HTMLTextAreaElement | null>(null);

  React.useEffect(() => {
    if (isEditing) {
      setDraft(extractMarkdownText(message.blocks));
      requestAnimationFrame(() => {
        const el = editRef.current;
        if (el) {
          el.focus();
          el.setSelectionRange(el.value.length, el.value.length);
        }
      });
    }
  }, [isEditing, message.blocks]);

  const handleSave = async () => {
    const trimmed = draft.trim();
    if (!trimmed) return;
    const nonMarkdown = message.blocks.filter((b) => b.type !== "markdown");
    const nextBlocks: MessageBlock[] = [
      { type: "markdown", text: trimmed },
      ...nonMarkdown,
    ];
    await onSaveEdit(message.id, nextBlocks);
  };

  const isOwn = message.author_id === currentPrincipalId;
  const isAgent = author?.kind === "agent";
  const displayName = author?.display_name ?? message.author_id;
  const initials = displayName
    .split(/\s+/)
    .slice(0, 2)
    .map((s) => s[0]?.toUpperCase() ?? "")
    .join("");

  const handleKeyDown = (e: React.KeyboardEvent<HTMLElement>) => {
    onRowKeyDown?.(e);
    if (e.defaultPrevented || isEditing) return;
    // Only run single-key message actions when the article itself is focused
    if (e.target !== e.currentTarget) return;
    if (e.metaKey || e.ctrlKey || e.altKey) return;

    const key = e.key.toLowerCase();
    if (key === "t" && !isThreadView && onOpenThread) {
      e.preventDefault();
      onOpenThread(message);
    } else if (key === "e" && isOwn) {
      e.preventDefault();
      onStartEdit(message.id);
    } else if (key === "r") {
      e.preventDefault();
      setEmojiPickerOpen(true);
    } else if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault();
      void onDelete(message.id);
    }
  };

  return (
    <article
      ref={rowRef}
      tabIndex={tabIndex}
      onFocus={onRowFocus}
      onKeyDown={handleKeyDown}
      className={`taut-message-row${isEditing ? " taut-message-editing" : ""}`}
      data-message-id={message.id}
    >
      <div
        className={`taut-avatar${isAgent ? " taut-avatar-agent" : isOwn ? "" : " taut-avatar-human-alt"}`}
        aria-hidden="true"
      >
        {isAgent ? <BotIcon size={18} /> : initials || "?"}
      </div>

      <div className="taut-message-body">
        <div className="taut-message-meta">
          <span className="taut-author-name">{displayName}</span>
          {isAgent && <span className="taut-agent-badge">AGENT</span>}
          <time className="taut-timestamp" dateTime={message.created_at}>
            {formatTime(message.created_at)}
          </time>
          {message.edited_at && (
            <span className="taut-edited-tag">(edited)</span>
          )}
        </div>

        {isEditing ? (
          <div className="taut-inline-edit">
            <Textarea
              ref={editRef}
              aria-label="Edit message"
              className="taut-edit-textarea"
              value={draft}
              onValueChange={setDraft}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.preventDefault();
                  onCancelEdit();
                } else if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  void handleSave();
                }
              }}
            />
            <div className="taut-inline-edit-actions">
              <Button
                className="taut-btn taut-btn-ghost taut-btn-xs"
                onClick={() => onCancelEdit()}
              >
                Cancel
              </Button>
              <Button
                className="taut-btn taut-btn-primary taut-btn-xs"
                onClick={() => void handleSave()}
              >
                Save Changes
              </Button>
              <span className="taut-edit-hint">
                Esc to cancel · Enter to save
              </span>
            </div>
          </div>
        ) : (
          <MessageBlocks
            blocks={message.blocks}
            principalsById={principalsById}
            onDecideApproval={onDecideApproval}
            onOpenCanvas={onOpenCanvas}
            onJoinHuddle={onJoinHuddle}
          />
        )}

        {message.reactions.length > 0 && (
          <div className="taut-reactions" role="group" aria-label="Reactions">
            {message.reactions.map((r) => {
              const active = r.principal_ids.includes(currentPrincipalId);
              return (
                <button
                  key={r.emoji}
                  type="button"
                  className={`taut-reaction-pill${active ? " taut-reaction-active" : ""}`}
                  aria-pressed={active}
                  onClick={() => void onToggleReaction(message.id, r.emoji)}
                >
                  <span>{r.emoji}</span>
                  <span className="taut-reaction-count">{r.count}</span>
                </button>
              );
            })}
            <EmojiPickerPopover
              triggerLabel="Add another reaction"
              triggerClassName="taut-reaction-pill"
              side="top"
              align="start"
              onSelect={(emoji) => void onToggleReaction(message.id, emoji)}
            >
              <SmilePlusIcon size={13} aria-hidden="true" />
            </EmojiPickerPopover>
          </div>
        )}

        {!isThreadView && message.reply_count > 0 && onOpenThread && (
          <button
            type="button"
            className="taut-thread-pill"
            onClick={() => onOpenThread(message)}
          >
            <MessageSquareIcon size={13} aria-hidden="true" />
            <span>
              {message.reply_count}{" "}
              {message.reply_count === 1 ? "reply" : "replies"}
            </span>
            <span className="taut-thread-pill-hint">View thread</span>
          </button>
        )}

        {isAgent && typeof author?.metadata?.harness === "string" && (
          <div className="taut-agent-footer">
            {author.display_name} · {author.metadata.harness} local paired
          </div>
        )}
      </div>

      {!isEditing && (
        <div
          className="taut-message-actions"
          role="toolbar"
          aria-label="Message actions"
        >
          {QUICK_REACTIONS.map((emoji) => (
            <button
              key={emoji}
              type="button"
              className="taut-action-btn"
              title={`React ${emoji}`}
              aria-label={`React ${emoji}`}
              onClick={() => void onToggleReaction(message.id, emoji)}
            >
              {emoji}
            </button>
          ))}
          <EmojiPickerPopover
            open={emojiPickerOpen}
            onOpenChange={setEmojiPickerOpen}
            triggerLabel="Add reaction"
            triggerClassName="taut-action-btn"
            side="top"
            align="end"
            onSelect={(emoji) => void onToggleReaction(message.id, emoji)}
          >
            <SmilePlusIcon size={14} aria-hidden="true" />
          </EmojiPickerPopover>
          {!isThreadView && onOpenThread && (
            <button
              type="button"
              className="taut-action-btn"
              title="Reply in thread (T)"
              aria-label="Reply in thread"
              onClick={() => onOpenThread(message)}
            >
              <MessageSquareIcon size={14} aria-hidden="true" />
            </button>
          )}
          {isOwn && (
            <button
              type="button"
              className="taut-action-btn"
              title="Edit message (E — no time limit)"
              aria-label="Edit message"
              onClick={() => onStartEdit(message.id)}
            >
              <PencilIcon size={14} aria-hidden="true" />
            </button>
          )}
          <button
            type="button"
            className="taut-action-btn taut-action-btn-danger"
            title="Delete message (Delete)"
            aria-label="Delete message"
            onClick={() => void onDelete(message.id)}
          >
            <Trash2Icon size={14} aria-hidden="true" />
          </button>
        </div>
      )}
    </article>
  );
}
