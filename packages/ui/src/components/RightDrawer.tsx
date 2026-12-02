import type {
  AgentRunId,
  AttachmentRecord,
  Channel,
  Message,
  MessageBlock,
  MessageId,
  Principal,
  PrincipalId,
  UiProfile,
} from "@taut/transport";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import {
  Slider,
  SliderControl,
  SliderIndicator,
  SliderThumb,
  SliderTrack,
  SliderValue,
} from "@ui-sdk/react/slider";
import { Textarea } from "@ui-sdk/react/textarea";
import {
  MessageSquareIcon,
  PaletteIcon,
  Redo2Icon,
  RotateCcwIcon,
  SaveIcon,
  Undo2Icon,
  XIcon,
} from "lucide-react";
import * as React from "react";
import type { TautUiAgentBridge } from "../agent/useTautUiAgent";
import { THEME_PRESETS } from "../theme/presets";
import { Composer } from "./Composer";
import { MessageItem } from "./MessageItem";

export type RightDrawerMode = "thread" | "customizer" | null;

export interface RightDrawerProps {
  mode: RightDrawerMode;
  width: number;
  channel: Channel | null;
  threadRoot: Message | null;
  threadReplies: Message[];
  principals: Principal[];
  principalsById: Map<PrincipalId, Principal>;
  currentPrincipalId: PrincipalId;
  editingMessageId: MessageId | null;
  profile: UiProfile | null;
  resolvedTokens: Record<string, string>;
  uiAgent: TautUiAgentBridge;
  onClose: () => void;
  onStartEdit: (messageId: MessageId) => void;
  onCancelEdit: () => void;
  onSaveEdit: (
    messageId: MessageId,
    nextBlocks: MessageBlock[],
  ) => Promise<void> | void;
  onDeleteMessage: (messageId: MessageId) => Promise<void> | void;
  onToggleReaction: (
    messageId: MessageId,
    emoji: string,
  ) => Promise<void> | void;
  onDecideApproval: (
    runId: AgentRunId,
    approvalId: string,
    approved: boolean,
  ) => Promise<void> | void;
  onSendThreadReply: (
    blocks: MessageBlock[],
    rawText: string,
  ) => Promise<void> | void;
  onTriggerAgentInThread: (
    agent: Principal,
    prompt: string,
  ) => Promise<void> | void;
  onUploadFile: (file: File) => Promise<AttachmentRecord>;
  onApplyPreset: (presetId: string) => void;
  onUpdateToken: (token: string, value: string) => void;
  onUpdateCustomCss: (css: string) => void;
  onUpdateSidebarWidth: (width: number) => void;
  onUpdateThreadWidth: (width: number) => void;
  onSaveProfile: () => Promise<void> | void;
  onResetProfile: () => void;
}

const TOKEN_FIELDS = [
  { key: "--taut-accent", label: "Accent Color (--taut-accent)" },
  { key: "--taut-bg", label: "Main Background (--taut-bg)" },
  { key: "--taut-sidebar-bg", label: "Sidebar Background (--taut-sidebar-bg)" },
  { key: "--taut-surface", label: "Surface Color (--taut-surface)" },
];

export function RightDrawer({
  mode,
  width,
  channel,
  threadRoot,
  threadReplies,
  principals,
  principalsById,
  currentPrincipalId,
  editingMessageId,
  profile,
  resolvedTokens,
  uiAgent,
  onClose,
  onStartEdit,
  onCancelEdit,
  onSaveEdit,
  onDeleteMessage,
  onToggleReaction,
  onDecideApproval,
  onSendThreadReply,
  onTriggerAgentInThread,
  onUploadFile,
  onApplyPreset,
  onUpdateToken,
  onUpdateCustomCss,
  onUpdateSidebarWidth,
  onUpdateThreadWidth,
  onSaveProfile,
  onResetProfile,
}: RightDrawerProps) {
  const [saving, setSaving] = React.useState(false);

  if (!mode) return null;

  const handleSave = async () => {
    setSaving(true);
    try {
      await onSaveProfile();
    } finally {
      setSaving(false);
    }
  };

  return (
    <aside
      className="taut-drawer"
      style={{ width: `${width}px`, minWidth: `${width}px` }}
      aria-label={mode === "thread" ? "Thread drawer" : "Live UI Customizer"}
    >
      {mode === "thread" && threadRoot ? (
        <div className="taut-drawer-inner">
          <header className="taut-drawer-header">
            <div className="taut-drawer-title-group">
              <MessageSquareIcon size={16} aria-hidden="true" />
              <h2>Thread</h2>
              {channel && (
                <span className="taut-muted-text">#{channel.name}</span>
              )}
            </div>
            <button
              type="button"
              className="taut-icon-btn"
              aria-label="Close thread"
              onClick={onClose}
            >
              <XIcon size={16} aria-hidden="true" />
            </button>
          </header>

          <div className="taut-drawer-scroll">
            <div className="taut-thread-parent">
              <MessageItem
                message={threadRoot}
                author={principalsById.get(threadRoot.author_id)}
                currentPrincipalId={currentPrincipalId}
                principalsById={principalsById}
                isEditing={editingMessageId === threadRoot.id}
                isThreadView
                onStartEdit={onStartEdit}
                onCancelEdit={onCancelEdit}
                onSaveEdit={onSaveEdit}
                onDelete={onDeleteMessage}
                onToggleReaction={onToggleReaction}
                onDecideApproval={onDecideApproval}
              />
            </div>

            <div className="taut-thread-divider">
              <span>
                {threadReplies.length}{" "}
                {threadReplies.length === 1 ? "reply" : "replies"}
              </span>
            </div>

            <div className="taut-thread-replies">
              {threadReplies.map((reply) => (
                <MessageItem
                  key={reply.id}
                  message={reply}
                  author={principalsById.get(reply.author_id)}
                  currentPrincipalId={currentPrincipalId}
                  principalsById={principalsById}
                  isEditing={editingMessageId === reply.id}
                  isThreadView
                  onStartEdit={onStartEdit}
                  onCancelEdit={onCancelEdit}
                  onSaveEdit={onSaveEdit}
                  onDelete={onDeleteMessage}
                  onToggleReaction={onToggleReaction}
                  onDecideApproval={onDecideApproval}
                />
              ))}
            </div>
          </div>

          <div className="taut-drawer-composer">
            <Composer
              ariaLabel="Reply in thread"
              placeholder="Reply in thread..."
              principals={principals}
              onSend={onSendThreadReply}
              onTriggerAgent={onTriggerAgentInThread}
              onUploadFile={onUploadFile}
            />
          </div>
        </div>
      ) : (
        <div className="taut-drawer-inner">
          <header className="taut-drawer-header">
            <div className="taut-drawer-title-group">
              <PaletteIcon size={16} aria-hidden="true" />
              <h2>Customize UI</h2>
            </div>
            <button
              type="button"
              className="taut-icon-btn"
              aria-label="Close customizer"
              onClick={onClose}
            >
              <XIcon size={16} aria-hidden="true" />
            </button>
          </header>

          <div className="taut-drawer-scroll taut-customizer-body">
            <section className="taut-customizer-section">
              <h3>Theme Presets</h3>
              <div className="taut-preset-grid">
                {THEME_PRESETS.map((preset) => {
                  const active = profile?.theme_name === preset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      className={`taut-preset-card${active ? " taut-preset-active" : ""}`}
                      aria-pressed={active}
                      onClick={() => onApplyPreset(preset.id)}
                    >
                      <span className="taut-preset-swatches" aria-hidden="true">
                        <span
                          className="taut-swatch"
                          style={{ background: preset.tokens["--taut-sidebar-bg"] }}
                        />
                        <span
                          className="taut-swatch"
                          style={{ background: preset.tokens["--taut-bg"] }}
                        />
                        <span
                          className="taut-swatch"
                          style={{ background: preset.tokens["--taut-accent"] }}
                        />
                      </span>
                      <span className="taut-preset-name">{preset.label}</span>
                      <span className="taut-preset-desc">
                        {preset.description}
                      </span>
                    </button>
                  );
                })}
              </div>
            </section>

            <section className="taut-customizer-section">
              <h3>Live Theme Tokens</h3>
              <div className="taut-token-list">
                {TOKEN_FIELDS.map((field) => {
                  const val = resolvedTokens[field.key] ?? "#111217";
                  const hexValue = /^#[0-9a-fA-F]{6}$/.test(val)
                    ? val
                    : "#6366f1";
                  return (
                    <div key={field.key} className="taut-token-row">
                      <label
                        htmlFor={`token-${field.key}`}
                        className="taut-token-label"
                      >
                        {field.label}
                      </label>
                      <div className="taut-token-inputs">
                        <input
                          type="color"
                          className="taut-color-picker"
                          aria-label={`${field.label} picker`}
                          value={hexValue}
                          onChange={(e) =>
                            onUpdateToken(field.key, e.target.value)
                          }
                        />
                        <Input
                          id={`token-${field.key}`}
                          aria-label={field.label}
                          className="taut-input taut-input-sm"
                          value={val}
                          onValueChange={(next) =>
                            onUpdateToken(field.key, next)
                          }
                        />
                      </div>
                    </div>
                  );
                })}
              </div>
            </section>

            <section className="taut-customizer-section">
              <h3>Pane Dimensions</h3>
              <div className="taut-slider-field">
                <div className="taut-slider-header">
                  <span>Sidebar Width</span>
                  <span className="taut-muted-text">
                    {profile?.sidebar_width ?? 264}px
                  </span>
                </div>
                <Slider
                  min={200}
                  max={420}
                  step={4}
                  value={profile?.sidebar_width ?? 264}
                  onValueChange={(v) => {
                    const num = Array.isArray(v) ? v[0] : v;
                    if (typeof num === "number") onUpdateSidebarWidth(num);
                  }}
                  className="taut-slider"
                >
                  <SliderControl className="taut-slider-control">
                    <SliderTrack className="taut-slider-track">
                      <SliderIndicator className="taut-slider-indicator" />
                      <SliderThumb
                        aria-label="Sidebar width"
                        className="taut-slider-thumb"
                      />
                    </SliderTrack>
                  </SliderControl>
                  <SliderValue className="taut-sr-only" />
                </Slider>
              </div>

              <div className="taut-slider-field">
                <div className="taut-slider-header">
                  <span>Right Drawer Width</span>
                  <span className="taut-muted-text">
                    {profile?.thread_width ?? 390}px
                  </span>
                </div>
                <Slider
                  min={300}
                  max={560}
                  step={4}
                  value={profile?.thread_width ?? 390}
                  onValueChange={(v) => {
                    const num = Array.isArray(v) ? v[0] : v;
                    if (typeof num === "number") onUpdateThreadWidth(num);
                  }}
                  className="taut-slider"
                >
                  <SliderControl className="taut-slider-control">
                    <SliderTrack className="taut-slider-track">
                      <SliderIndicator className="taut-slider-indicator" />
                      <SliderThumb
                        aria-label="Thread drawer width"
                        className="taut-slider-thumb"
                      />
                    </SliderTrack>
                  </SliderControl>
                  <SliderValue className="taut-sr-only" />
                </Slider>
              </div>
            </section>

            <section className="taut-customizer-section">
              <h3>Custom CSS</h3>
              <Textarea
                aria-label="Custom CSS"
                placeholder=".taut-message-row { border-radius: 10px; }"
                className="taut-textarea taut-code-textarea"
                rows={5}
                value={profile?.custom_css ?? ""}
                onValueChange={onUpdateCustomCss}
              />
            </section>

            <section className="taut-customizer-section">
              <h3>Agent UI History</h3>
              <div className="taut-history-row">
                <Button
                  className="taut-btn taut-btn-ghost taut-btn-xs"
                  disabled={!uiAgent.canUndo}
                  onClick={() => void uiAgent.undo()}
                >
                  <Undo2Icon size={13} aria-hidden="true" />
                  Undo
                </Button>
                <Button
                  className="taut-btn taut-btn-ghost taut-btn-xs"
                  disabled={!uiAgent.canRedo}
                  onClick={() => uiAgent.redo()}
                >
                  <Redo2Icon size={13} aria-hidden="true" />
                  Redo
                </Button>
                <span className="taut-muted-text">
                  {uiAgent.lastActionLabel ?? "No recorded UI actions yet"}
                </span>
              </div>
            </section>
          </div>

          <footer className="taut-drawer-footer">
            <Button
              className="taut-btn taut-btn-ghost"
              onClick={onResetProfile}
            >
              <RotateCcwIcon size={14} aria-hidden="true" />
              Reset
            </Button>
            <Button
              className="taut-btn taut-btn-primary"
              disabled={saving}
              onClick={() => void handleSave()}
            >
              <SaveIcon size={14} aria-hidden="true" />
              {saving ? "Saving..." : "Save Profile"}
            </Button>
          </footer>
        </div>
      )}
    </aside>
  );
}
