import type {
  AgentRunId,
  MessageBlock,
  Principal,
  PrincipalId,
} from "@taut/transport";
import { Button } from "@ui-sdk/react/button";
import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import {
  CheckCircle2Icon,
  ChevronRightIcon,
  Code2Icon,
  FileTextIcon,
  HeadphonesIcon,
  LayoutGridIcon,
  Loader2Icon,
  PaperclipIcon,
  ShieldAlertIcon,
  SparklesIcon,
  TerminalIcon,
  XCircleIcon,
} from "lucide-react";
import * as React from "react";
import { formatBytes } from "../utils/channels";

export interface MessageBlocksProps {
  blocks: MessageBlock[];
  principalsById: Map<PrincipalId, Principal>;
  onDecideApproval?: (
    runId: AgentRunId,
    approvalId: string,
    approved: boolean,
  ) => Promise<void> | void;
  onOpenCanvas?: (canvasId: string, title: string) => void;
  onJoinHuddle?: (huddleId: string) => void;
}

function renderInlineMarkdown(text: string): React.ReactNode[] {
  const tokenRegex =
    /(`[^`]+`|\*\*[^*]+\*\*|_[^_]+_|@[a-zA-Z0-9_-]+|#[a-zA-Z0-9_/-]+)/g;
  const parts: React.ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;

  while ((match = tokenRegex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      parts.push(text.slice(lastIndex, match.index));
    }
    const token = match[0];
    const key = `${match.index}-${token}`;
    if (token.startsWith("`") && token.endsWith("`")) {
      parts.push(
        <code key={key} className="taut-inline-code">
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith("**") && token.endsWith("**")) {
      parts.push(<strong key={key}>{token.slice(2, -2)}</strong>);
    } else if (token.startsWith("_") && token.endsWith("_")) {
      parts.push(<em key={key}>{token.slice(1, -1)}</em>);
    } else if (token.startsWith("@")) {
      parts.push(
        <span key={key} className="taut-mention-pill">
          {token}
        </span>,
      );
    } else if (token.startsWith("#")) {
      parts.push(
        <span key={key} className="taut-channel-pill">
          {token}
        </span>,
      );
    } else {
      parts.push(token);
    }
    lastIndex = match.index + token.length;
  }

  if (lastIndex < text.length) {
    parts.push(text.slice(lastIndex));
  }
  return parts;
}

function MarkdownBlock({ text }: { text: string }) {
  const lines = text.split("\n");
  return (
    <div className="taut-block-markdown">
      {lines.map((line, i) => (
        <p key={i} className="taut-md-line">
          {line ? renderInlineMarkdown(line) : <br />}
        </p>
      ))}
    </div>
  );
}

function CodeDiffBlock({
  block,
}: {
  block: Extract<MessageBlock, { type: "code_diff" }>;
}) {
  const lines = block.unified_diff.split("\n");
  return (
    <div className="taut-block-card taut-code-diff" data-block-type="code_diff">
      <div className="taut-block-card-header">
        <span className="taut-block-title">
          <Code2Icon size={14} aria-hidden="true" />
          <code>{block.file_path}</code>
          {block.language && (
            <span className="taut-badge-subtle">{block.language}</span>
          )}
        </span>
        <span className="taut-diff-stats">
          <span className="taut-diff-stat-add">+{block.additions}</span>
          <span className="taut-diff-stat-del">-{block.deletions}</span>
        </span>
      </div>
      <pre className="taut-diff-pre">
        {lines.map((line, idx) => {
          let cls = "taut-diff-line";
          if (line.startsWith("+") && !line.startsWith("+++")) {
            cls += " taut-diff-line-add";
          } else if (line.startsWith("-") && !line.startsWith("---")) {
            cls += " taut-diff-line-del";
          } else if (line.startsWith("@@")) {
            cls += " taut-diff-line-hunk";
          }
          return (
            <div key={idx} className={cls}>
              {line}
            </div>
          );
        })}
      </pre>
    </div>
  );
}

function AgentToolCallBlock({
  block,
}: {
  block: Extract<MessageBlock, { type: "agent_tool_call" }>;
}) {
  const statusIcon =
    block.status === "succeeded" ? (
      <CheckCircle2Icon size={14} className="taut-text-success" aria-hidden="true" />
    ) : block.status === "failed" ? (
      <XCircleIcon size={14} className="taut-text-danger" aria-hidden="true" />
    ) : (
      <Loader2Icon size={14} className="taut-spin taut-text-accent" aria-hidden="true" />
    );

  return (
    <Collapsible className="taut-block-card taut-tool-call" data-block-type="agent_tool_call">
      <CollapsibleTrigger className="taut-tool-call-trigger">
        <ChevronRightIcon size={14} className="taut-chevron" aria-hidden="true" />
        <TerminalIcon size={14} aria-hidden="true" />
        <span className="taut-tool-name">{block.tool_name}</span>
        {statusIcon}
        <span className="taut-tool-summary">{block.summary}</span>
        {block.duration_ms !== null && (
          <span className="taut-badge-subtle">{block.duration_ms}ms</span>
        )}
      </CollapsibleTrigger>
      <CollapsiblePanel className="taut-tool-call-panel">
        <div className="taut-tool-json-grid">
          <div>
            <div className="taut-tool-json-label">Input</div>
            <pre className="taut-tool-json">
              {JSON.stringify(block.input, null, 2)}
            </pre>
          </div>
          {block.output !== null && (
            <div>
              <div className="taut-tool-json-label">Output</div>
              <pre className="taut-tool-json">
                {JSON.stringify(block.output, null, 2)}
              </pre>
            </div>
          )}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

function ApprovalCardBlock({
  block,
  principalsById,
  onDecideApproval,
}: {
  block: Extract<MessageBlock, { type: "approval_card" }>;
  principalsById: Map<PrincipalId, Principal>;
  onDecideApproval?: MessageBlocksProps["onDecideApproval"];
}) {
  const decider = block.decided_by
    ? principalsById.get(block.decided_by)?.display_name ?? block.decided_by
    : null;

  return (
    <div
      className={`taut-block-card taut-approval-card taut-approval-${block.status}`}
      data-block-type="approval_card"
      data-approval-status={block.status}
    >
      <div className="taut-block-card-header">
        <span className="taut-block-title">
          <ShieldAlertIcon size={15} className="taut-text-warning" aria-hidden="true" />
          <strong>{block.title}</strong>
        </span>
        <span className={`taut-status-pill taut-status-${block.status}`}>
          {block.status}
        </span>
      </div>
      <p className="taut-approval-desc">{block.description}</p>
      <div className="taut-approval-meta">
        <span className="taut-badge-subtle">{block.action_kind}</span>
        {block.scope && <span className="taut-badge-subtle">{block.scope}</span>}
      </div>
      {block.status === "pending" ? (
        <div className="taut-approval-actions">
          <Button
            className="taut-btn taut-btn-approve"
            onClick={() =>
              onDecideApproval?.(block.run_id, block.approval_id, true)
            }
          >
            <CheckCircle2Icon size={14} aria-hidden="true" />
            Approve
          </Button>
          <Button
            className="taut-btn taut-btn-deny"
            onClick={() =>
              onDecideApproval?.(block.run_id, block.approval_id, false)
            }
          >
            <XCircleIcon size={14} aria-hidden="true" />
            Deny
          </Button>
        </div>
      ) : (
        <div className="taut-approval-decided">
          {block.status === "approved" ? "Approved" : "Denied"}
          {decider ? ` by ${decider}` : ""}
        </div>
      )}
    </div>
  );
}

export function MessageBlocks({
  blocks,
  principalsById,
  onDecideApproval,
  onOpenCanvas,
  onJoinHuddle,
}: MessageBlocksProps) {
  return (
    <div className="taut-blocks">
      {blocks.map((block, index) => {
        switch (block.type) {
          case "markdown":
            return <MarkdownBlock key={index} text={block.text} />;
          case "code_diff":
            return <CodeDiffBlock key={index} block={block} />;
          case "agent_tool_call":
            return <AgentToolCallBlock key={index} block={block} />;
          case "approval_card":
            return (
              <ApprovalCardBlock
                key={index}
                block={block}
                principalsById={principalsById}
                onDecideApproval={onDecideApproval}
              />
            );
          case "attachment":
            return (
              <div
                key={index}
                className="taut-block-card taut-attachment-card"
                data-block-type="attachment"
              >
                <PaperclipIcon size={15} aria-hidden="true" />
                <div className="taut-attachment-info">
                  <a
                    href={block.url}
                    target="_blank"
                    rel="noreferrer"
                    className="taut-attachment-name"
                  >
                    {block.filename}
                  </a>
                  <span className="taut-attachment-meta">
                    {block.mime_type} · {formatBytes(block.size_bytes)}
                  </span>
                </div>
              </div>
            );
          case "canvas_embed":
            return (
              <div
                key={index}
                className="taut-block-card taut-canvas-card"
                data-block-type="canvas_embed"
              >
                <div className="taut-block-card-header">
                  <span className="taut-block-title">
                    <FileTextIcon size={14} aria-hidden="true" />
                    <strong>{block.title}</strong>
                  </span>
                  <Button
                    className="taut-btn taut-btn-ghost taut-btn-xs"
                    onClick={() => onOpenCanvas?.(block.canvas_id, block.title)}
                  >
                    Open Canvas
                  </Button>
                </div>
                {block.preview_text && (
                  <p className="taut-block-card-body">{block.preview_text}</p>
                )}
              </div>
            );
          case "huddle_card": {
            const names = block.participant_ids
              .map((id) => principalsById.get(id)?.display_name ?? id)
              .join(", ");
            return (
              <div
                key={index}
                className="taut-block-card taut-huddle-card"
                data-block-type="huddle_card"
              >
                <div className="taut-block-card-header">
                  <span className="taut-block-title">
                    <HeadphonesIcon size={14} aria-hidden="true" />
                    <strong>
                      {block.active ? "Live Huddle" : "Ended Huddle"}
                    </strong>
                    {block.active && <span className="taut-live-dot" />}
                  </span>
                  {block.active && (
                    <Button
                      className="taut-btn taut-btn-primary taut-btn-xs"
                      onClick={() => onJoinHuddle?.(block.huddle_id)}
                    >
                      Join Huddle
                    </Button>
                  )}
                </div>
                <p className="taut-block-card-body">
                  {names ? `Participants: ${names}` : "Ready to talk"}
                </p>
              </div>
            );
          }
          case "custom_widget":
            return (
              <div
                key={index}
                className="taut-block-card taut-widget-card"
                data-block-type="custom_widget"
              >
                <div className="taut-block-card-header">
                  <span className="taut-block-title">
                    <LayoutGridIcon size={14} aria-hidden="true" />
                    <strong>{block.title}</strong>
                  </span>
                  <span className="taut-badge-subtle">
                    <SparklesIcon size={11} aria-hidden="true" /> Widget
                  </span>
                </div>
                <pre className="taut-tool-json">
                  {JSON.stringify(block.props, null, 2)}
                </pre>
              </div>
            );
        }
      })}
    </div>
  );
}
