import type {
  AttachmentRecord,
  MessageBlock,
  Principal,
} from "@taut/transport";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import {
  AtSignIcon,
  BotIcon,
  PaperclipIcon,
  SendHorizontalIcon,
  SlashIcon,
  SmileIcon,
  XIcon,
} from "lucide-react";
import * as React from "react";
import { formatBytes } from "../utils/channels";
import { EmojiPickerPopover } from "./EmojiPickerPopover";

export interface ComposerCommand {
  name: string;
  description: string;
}

const SLASH_COMMANDS: ComposerCommand[] = [
  { name: "/new-channel", description: "Create a new channel or subchannel" },
  { name: "/search", description: "Search workspace messages (Cmd/Ctrl+G)" },
  { name: "/theme", description: "Open Live UI Customizer" },
  { name: "/shortcuts", description: "View & remap keyboard shortcuts" },
  { name: "/huddle", description: "Post a live Huddle card in this channel" },
];

export interface ComposerProps {
  placeholder: string;
  ariaLabel: string;
  principals: Principal[];
  inputRef?: React.RefObject<HTMLTextAreaElement | null>;
  onSend: (blocks: MessageBlock[], rawText: string) => Promise<void> | void;
  onTriggerAgent?: (agent: Principal, prompt: string) => Promise<void> | void;
  onUploadFile?: (file: File) => Promise<AttachmentRecord>;
  onEditLastMessage?: () => void;
  onSlashCommand?: (command: string, args: string) => void;
}

export function Composer({
  placeholder,
  ariaLabel,
  principals,
  inputRef,
  onSend,
  onTriggerAgent,
  onUploadFile,
  onEditLastMessage,
  onSlashCommand,
}: ComposerProps) {
  const [text, setText] = React.useState("");
  const [attachments, setAttachments] = React.useState<AttachmentRecord[]>([]);
  const [uploading, setUploading] = React.useState(false);
  const [dragActive, setDragActive] = React.useState(false);
  const [showMentions, setShowMentions] = React.useState(false);
  const [showCommands, setShowCommands] = React.useState(false);
  const [mentionIndex, setMentionIndex] = React.useState(0);
  const [commandIndex, setCommandIndex] = React.useState(0);
  const fileInputRef = React.useRef<HTMLInputElement | null>(null);
  const internalRef = React.useRef<HTMLTextAreaElement | null>(null);
  const textareaRef = inputRef ?? internalRef;

  const mentionMatch = text.match(/(?:^|\s)@([a-zA-Z0-9_-]*)$/);
  const commandMatch = text.match(/^\/([a-zA-Z0-9_-]*)$/);

  const agents = React.useMemo(
    () => principals.filter((p) => p.kind === "agent"),
    [principals],
  );

  const filteredMentions = React.useMemo(() => {
    const q = (mentionMatch?.[1] ?? "").toLowerCase();
    return principals
      .filter(
        (p) =>
          p.handle.toLowerCase().includes(q) ||
          p.display_name.toLowerCase().includes(q),
      )
      .sort((a, b) => (a.kind === "agent" && b.kind !== "agent" ? -1 : 0));
  }, [principals, mentionMatch]);

  const filteredCommands = React.useMemo(() => {
    const q = (commandMatch?.[1] ?? "").toLowerCase();
    return SLASH_COMMANDS.filter(
      (c) =>
        c.name.slice(1).includes(q) || c.description.toLowerCase().includes(q),
    );
  }, [commandMatch]);

  const mentionPopupOpen =
    (showMentions || Boolean(mentionMatch)) && filteredMentions.length > 0;
  const commandPopupOpen =
    !mentionPopupOpen &&
    (showCommands || Boolean(commandMatch)) &&
    filteredCommands.length > 0;

  React.useEffect(() => {
    setMentionIndex(0);
  }, [filteredMentions.length, mentionMatch?.[1]]);

  React.useEffect(() => {
    setCommandIndex(0);
  }, [filteredCommands.length, commandMatch?.[1]]);

  const insertMention = (principal: Principal) => {
    setText((prev) => {
      if (/(?:^|\s)@[a-zA-Z0-9_-]*$/.test(prev)) {
        return prev.replace(/@[a-zA-Z0-9_-]*$/, `@${principal.handle} `);
      }
      const sep = prev && !prev.endsWith(" ") ? " " : "";
      return `${prev}${sep}@${principal.handle} `;
    });
    setShowMentions(false);
    textareaRef.current?.focus();
  };

  const insertEmoji = (emoji: string) => {
    setText((prev) => `${prev}${prev && !prev.endsWith(" ") ? " " : ""}${emoji} `);
    textareaRef.current?.focus();
  };

  const applySlashCommand = (cmd: ComposerCommand) => {
    setShowCommands(false);
    setText("");
    onSlashCommand?.(cmd.name, "");
  };

  const handleFiles = async (fileList: FileList | null) => {
    if (!fileList || !onUploadFile || fileList.length === 0) return;
    setUploading(true);
    try {
      const uploaded: AttachmentRecord[] = [];
      for (const file of Array.from(fileList)) {
        const record = await onUploadFile(file);
        uploaded.push(record);
      }
      setAttachments((prev) => [...prev, ...uploaded]);
    } finally {
      setUploading(false);
      if (fileInputRef.current) fileInputRef.current.value = "";
    }
  };

  const submit = async () => {
    const trimmed = text.trim();
    if (!trimmed && attachments.length === 0) return;

    if (trimmed.startsWith("/") && attachments.length === 0) {
      const [cmd, ...rest] = trimmed.split(/\s+/);
      if (cmd && SLASH_COMMANDS.some((c) => c.name === cmd)) {
        setText("");
        setShowCommands(false);
        onSlashCommand?.(cmd, rest.join(" "));
        return;
      }
    }

    const blocks: MessageBlock[] = [];
    if (trimmed) {
      blocks.push({ type: "markdown", text: trimmed });
    }
    for (const att of attachments) {
      blocks.push({
        type: "attachment",
        attachment_id: att.id,
        filename: att.filename,
        mime_type: att.mime_type,
        size_bytes: att.size_bytes,
        url: att.url,
      });
    }

    setText("");
    setAttachments([]);
    setShowMentions(false);
    setShowCommands(false);

    await onSend(blocks, trimmed);

    if (trimmed && onTriggerAgent) {
      for (const agent of agents) {
        const handlePattern = new RegExp(`@${agent.handle}\\b`, "i");
        if (handlePattern.test(trimmed)) {
          const prompt = trimmed.replace(handlePattern, "").trim() || trimmed;
          await onTriggerAgent(agent, prompt);
          break;
        }
      }
    }
  };

  const activePopupOptionId = mentionPopupOpen
    ? `taut-mention-opt-${mentionIndex}`
    : commandPopupOpen
      ? `taut-cmd-opt-${commandIndex}`
      : undefined;

  return (
    <div
      className={`taut-composer-wrap${dragActive ? " taut-composer-drag" : ""}`}
      onDragOver={(e) => {
        e.preventDefault();
        setDragActive(true);
      }}
      onDragLeave={() => setDragActive(false)}
      onDrop={(e) => {
        e.preventDefault();
        setDragActive(false);
        void handleFiles(e.dataTransfer.files);
      }}
    >
      {mentionPopupOpen && (
        <div
          id="taut-composer-mentions"
          className="taut-composer-popup"
          role="listbox"
          aria-label="Mention agent or member"
        >
          <div className="taut-composer-popup-header">
            Mention an agent or teammate · ↑↓ to navigate · Enter/Tab to select
          </div>
          {filteredMentions.map((p, idx) => (
            <button
              key={p.id}
              id={`taut-mention-opt-${idx}`}
              type="button"
              role="option"
              aria-selected={idx === mentionIndex}
              className="taut-composer-popup-item"
              onMouseEnter={() => setMentionIndex(idx)}
              onClick={() => insertMention(p)}
            >
              <span className="taut-composer-popup-primary">
                {p.kind === "agent" && (
                  <BotIcon size={14} className="taut-text-accent" aria-hidden="true" />
                )}
                <strong>@{p.handle}</strong>
                <span className="taut-muted-text">{p.display_name}</span>
              </span>
              {p.kind === "agent" && (
                <span className="taut-agent-badge">AGENT</span>
              )}
            </button>
          ))}
        </div>
      )}

      {commandPopupOpen && (
        <div
          id="taut-composer-commands"
          className="taut-composer-popup"
          role="listbox"
          aria-label="Slash commands"
        >
          <div className="taut-composer-popup-header">
            Commands · ↑↓ to navigate · Enter/Tab to run
          </div>
          {filteredCommands.map((cmd, idx) => (
            <button
              key={cmd.name}
              id={`taut-cmd-opt-${idx}`}
              type="button"
              role="option"
              aria-selected={idx === commandIndex}
              className="taut-composer-popup-item"
              onMouseEnter={() => setCommandIndex(idx)}
              onClick={() => applySlashCommand(cmd)}
            >
              <strong>{cmd.name}</strong>
              <span className="taut-muted-text">{cmd.description}</span>
            </button>
          ))}
        </div>
      )}

      {attachments.length > 0 && (
        <div className="taut-composer-attachments">
          {attachments.map((att) => (
            <div key={att.id} className="taut-attachment-chip">
              <PaperclipIcon size={12} aria-hidden="true" />
              <span>{att.filename}</span>
              <span className="taut-muted-text">
                ({formatBytes(att.size_bytes)})
              </span>
              <button
                type="button"
                aria-label={`Remove ${att.filename}`}
                className="taut-chip-remove"
                onClick={() =>
                  setAttachments((prev) => prev.filter((a) => a.id !== att.id))
                }
              >
                <XIcon size={12} aria-hidden="true" />
              </button>
            </div>
          ))}
        </div>
      )}

      <div className="taut-composer-box">
        <Textarea
          ref={textareaRef}
          aria-label={ariaLabel}
          aria-expanded={mentionPopupOpen || commandPopupOpen}
          aria-controls={
            mentionPopupOpen
              ? "taut-composer-mentions"
              : commandPopupOpen
                ? "taut-composer-commands"
                : undefined
          }
          aria-activedescendant={activePopupOptionId}
          placeholder={placeholder}
          className="taut-composer-textarea"
          value={text}
          onValueChange={setText}
          rows={2}
          onKeyDown={(e) => {
            if (mentionPopupOpen) {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setMentionIndex((i) => (i + 1) % filteredMentions.length);
                return;
              }
              if (e.key === "ArrowUp") {
                e.preventDefault();
                setMentionIndex(
                  (i) =>
                    (i - 1 + filteredMentions.length) % filteredMentions.length,
                );
                return;
              }
              if ((e.key === "Enter" && !e.shiftKey) || e.key === "Tab") {
                const chosen = filteredMentions[mentionIndex];
                if (chosen) {
                  e.preventDefault();
                  insertMention(chosen);
                  return;
                }
              }
              if (e.key === "Escape") {
                e.preventDefault();
                setShowMentions(false);
                return;
              }
            }

            if (commandPopupOpen) {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setCommandIndex((i) => (i + 1) % filteredCommands.length);
                return;
              }
              if (e.key === "ArrowUp") {
                e.preventDefault();
                setCommandIndex(
                  (i) =>
                    (i - 1 + filteredCommands.length) % filteredCommands.length,
                );
                return;
              }
              if ((e.key === "Enter" && !e.shiftKey) || e.key === "Tab") {
                const chosen = filteredCommands[commandIndex];
                if (chosen) {
                  e.preventDefault();
                  applySlashCommand(chosen);
                  return;
                }
              }
              if (e.key === "Escape") {
                e.preventDefault();
                setShowCommands(false);
                return;
              }
            }

            if (e.key === "ArrowUp" && text === "" && onEditLastMessage) {
              e.preventDefault();
              onEditLastMessage();
              return;
            }
            if (e.key === "Escape") {
              setShowMentions(false);
              setShowCommands(false);
              return;
            }
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void submit();
            }
          }}
        />
        <div className="taut-composer-toolbar">
          <div className="taut-composer-tools">
            <input
              ref={fileInputRef}
              type="file"
              multiple
              hidden
              aria-label="Upload attachment"
              onChange={(e) => void handleFiles(e.target.files)}
            />
            {onUploadFile && (
              <button
                type="button"
                className="taut-icon-btn"
                title="Attach file (or drag & drop)"
                aria-label="Attach file"
                disabled={uploading}
                onClick={() => fileInputRef.current?.click()}
              >
                <PaperclipIcon size={15} aria-hidden="true" />
              </button>
            )}
            <EmojiPickerPopover
              triggerLabel="Insert emoji"
              triggerClassName="taut-icon-btn"
              side="top"
              align="start"
              onSelect={insertEmoji}
            >
              <SmileIcon size={15} aria-hidden="true" />
            </EmojiPickerPopover>
            <button
              type="button"
              className="taut-icon-btn"
              title="Mention @agent or teammate"
              aria-label="Mention agent"
              onClick={() => {
                setShowCommands(false);
                setShowMentions((v) => !v);
              }}
            >
              <AtSignIcon size={15} aria-hidden="true" />
            </button>
            <button
              type="button"
              className="taut-icon-btn"
              title="Slash commands"
              aria-label="Slash commands"
              onClick={() => {
                setShowMentions(false);
                setShowCommands((v) => !v);
              }}
            >
              <SlashIcon size={15} aria-hidden="true" />
            </button>
            <span className="taut-composer-hint">
              Enter to send · ↑ to edit last · @codex to invoke agent
            </span>
          </div>
          <Button
            className="taut-send-btn"
            aria-label="Send message"
            disabled={uploading || (!text.trim() && attachments.length === 0)}
            onClick={() => void submit()}
          >
            <SendHorizontalIcon size={15} aria-hidden="true" />
          </Button>
        </div>
      </div>
    </div>
  );
}
