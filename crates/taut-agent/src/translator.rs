use chrono::Utc;
use serde_json::{Value, json};
use taut_protocol::{
    AgentHarnessKind, AgentRunEvent, AgentRunEventKind, AgentRunId, AgentRunStatus, ApprovalStatus,
    MessageBlock, ToolCallStatus, new_id,
};

use crate::error::AgentError;
use crate::harness::AgentOutput;

/// Accumulates normalized `taut-protocol` events and rich [`MessageBlock`]s for a single agent run.
#[derive(Debug, Clone)]
pub struct EventAccumulator {
    run_id: AgentRunId,
    next_seq: i64,
    events: Vec<AgentRunEvent>,
    blocks: Vec<MessageBlock>,
    markdown_buffer: String,
    failed: bool,
}

impl EventAccumulator {
    pub fn new(run_id: impl Into<AgentRunId>) -> Self {
        Self {
            run_id: run_id.into(),
            next_seq: 1,
            events: Vec::new(),
            blocks: Vec::new(),
            markdown_buffer: String::new(),
            failed: false,
        }
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn has_markdown(&self) -> bool {
        !self.markdown_buffer.trim().is_empty()
            || self
                .blocks
                .iter()
                .any(|b| matches!(b, MessageBlock::Markdown { text } if !text.trim().is_empty()))
    }

    pub fn has_pending_approval(&self) -> bool {
        self.blocks.iter().any(|b| {
            matches!(
                b,
                MessageBlock::ApprovalCard {
                    status: ApprovalStatus::Pending,
                    ..
                }
            )
        })
    }

    fn push_event(&mut self, kind: AgentRunEventKind, payload: Value) {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.events.push(AgentRunEvent {
            id: new_id(),
            run_id: self.run_id.clone(),
            seq,
            kind,
            payload,
            created_at: Utc::now(),
        });
    }

    /// Flushes buffered markdown text deltas into a single [`MessageBlock::Markdown`].
    pub fn flush_markdown(&mut self) {
        if !self.markdown_buffer.is_empty() {
            let text = std::mem::take(&mut self.markdown_buffer);
            if !text.trim().is_empty() {
                self.blocks.push(MessageBlock::Markdown { text });
            }
        }
    }

    pub fn record_started(&mut self, harness: AgentHarnessKind, detail: Value) {
        self.push_event(
            AgentRunEventKind::Started,
            json!({
                "harness": harness,
                "detail": detail,
            }),
        );
    }

    /// Appends a streaming text delta, buffering consecutive chunks into one Markdown block.
    pub fn record_text_delta(&mut self, delta: impl AsRef<str>) {
        let delta = delta.as_ref();
        if delta.is_empty() {
            return;
        }
        self.markdown_buffer.push_str(delta);
        self.push_event(AgentRunEventKind::TextDelta, json!({ "delta": delta }));
    }

    /// Records a standalone Markdown block immediately.
    pub fn record_markdown_block(&mut self, text: impl Into<String>) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        self.flush_markdown();
        self.push_event(AgentRunEventKind::TextDelta, json!({ "delta": text }));
        self.blocks.push(MessageBlock::Markdown { text });
    }

    /// Records or updates an [`MessageBlock::AgentToolCall`] by `call_id`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_tool_call(
        &mut self,
        call_id: impl Into<String>,
        tool_name: impl Into<String>,
        status: ToolCallStatus,
        summary: impl Into<String>,
        input: Value,
        output: Option<Value>,
        duration_ms: Option<u64>,
    ) {
        self.flush_markdown();
        let call_id = call_id.into();
        let tool_name = tool_name.into();
        let summary = summary.into();

        self.push_event(
            AgentRunEventKind::ToolCall,
            json!({
                "call_id": call_id,
                "tool_name": tool_name,
                "status": status,
                "summary": summary,
                "input": input,
                "output": output,
                "duration_ms": duration_ms,
            }),
        );

        if let Some(existing) = self.blocks.iter_mut().find(|block| {
            matches!(
                block,
                MessageBlock::AgentToolCall { call_id: existing_id, .. } if existing_id == &call_id
            )
        }) {
            if let MessageBlock::AgentToolCall {
                tool_name: existing_name,
                status: existing_status,
                summary: existing_summary,
                input: existing_input,
                output: existing_output,
                duration_ms: existing_duration,
                ..
            } = existing
            {
                if !tool_name.is_empty() {
                    *existing_name = tool_name;
                }
                *existing_status = status;
                if !summary.is_empty() {
                    *existing_summary = summary;
                }
                if !input.is_null() && input != json!({}) {
                    *existing_input = input;
                }
                if output.is_some() {
                    *existing_output = output;
                }
                if duration_ms.is_some() {
                    *existing_duration = duration_ms;
                }
            }
            return;
        }

        self.blocks.push(MessageBlock::AgentToolCall {
            run_id: self.run_id.clone(),
            call_id,
            tool_name,
            status,
            summary,
            input,
            output,
            duration_ms,
        });
    }

    /// Updates an existing tool call block's completion result (or creates one if unseen).
    pub fn update_tool_call_result(
        &mut self,
        call_id: &str,
        status: ToolCallStatus,
        output: Option<Value>,
        summary: Option<String>,
    ) {
        let existing_name = self.blocks.iter().find_map(|block| match block {
            MessageBlock::AgentToolCall {
                call_id: id,
                tool_name,
                ..
            } if id == call_id => Some(tool_name.clone()),
            _ => None,
        });
        let tool_name = existing_name.unwrap_or_else(|| "tool".to_string());
        let summary_text = summary.unwrap_or_else(|| match status {
            ToolCallStatus::Succeeded => format!("{tool_name} completed"),
            ToolCallStatus::Failed => format!("{tool_name} failed"),
            ToolCallStatus::Running => format!("{tool_name} running"),
            ToolCallStatus::Pending => format!("{tool_name} pending"),
        });
        self.record_tool_call(
            call_id.to_string(),
            tool_name,
            status,
            summary_text,
            Value::Null,
            output,
            None,
        );
    }

    /// Records a [`MessageBlock::CodeDiff`] with automatically computed line stats and language.
    pub fn record_code_diff(
        &mut self,
        file_path: impl Into<String>,
        language: Option<String>,
        unified_diff: impl Into<String>,
    ) {
        self.flush_markdown();
        let file_path = file_path.into();
        let unified_diff = unified_diff.into();
        let language = language.or_else(|| infer_language_from_path(&file_path));
        let (additions, deletions) = count_diff_stats(&unified_diff);

        self.push_event(
            AgentRunEventKind::CodeDiff,
            json!({
                "file_path": file_path,
                "language": language,
                "additions": additions,
                "deletions": deletions,
            }),
        );

        self.blocks.push(MessageBlock::CodeDiff {
            file_path,
            language,
            unified_diff,
            additions,
            deletions,
        });
    }

    /// Records a pending [`MessageBlock::ApprovalCard`].
    pub fn record_approval_request(
        &mut self,
        approval_id: impl Into<String>,
        title: impl Into<String>,
        description: impl Into<String>,
        action_kind: impl Into<String>,
        scope: Option<String>,
    ) {
        self.flush_markdown();
        let approval_id = approval_id.into();
        let title = title.into();
        let description = description.into();
        let action_kind = action_kind.into();

        self.push_event(
            AgentRunEventKind::ApprovalRequested,
            json!({
                "approval_id": approval_id,
                "title": title,
                "description": description,
                "action_kind": action_kind,
                "scope": scope,
            }),
        );

        self.blocks.push(MessageBlock::ApprovalCard {
            run_id: self.run_id.clone(),
            approval_id,
            title,
            description,
            action_kind,
            scope,
            status: ApprovalStatus::Pending,
            decided_by: None,
            decided_at: None,
        });
    }

    pub fn record_completed(&mut self, detail: Value) {
        self.flush_markdown();
        self.push_event(AgentRunEventKind::Completed, detail);
    }

    pub fn record_failed(&mut self, message: impl Into<String>) {
        self.flush_markdown();
        self.failed = true;
        self.push_event(AgentRunEventKind::Failed, json!({ "error": message.into() }));
    }

    /// Finalizes accumulated events and blocks into an [`AgentOutput`].
    pub fn finish(mut self, session_ref: Option<String>) -> AgentOutput {
        self.flush_markdown();
        let status = if self.failed {
            AgentRunStatus::Failed
        } else if self.has_pending_approval() {
            AgentRunStatus::WaitingApproval
        } else {
            AgentRunStatus::Completed
        };

        if status == AgentRunStatus::Completed
            && !self
                .events
                .iter()
                .any(|e| matches!(e.kind, AgentRunEventKind::Completed))
        {
            self.push_event(
                AgentRunEventKind::Completed,
                json!({ "status": "completed" }),
            );
        }

        AgentOutput {
            blocks: self.blocks,
            events: self.events,
            status,
            session_ref,
        }
    }
}

/// Counts added and deleted lines in a unified diff string, ignoring `+++`/`---` headers.
pub fn count_diff_stats(unified_diff: &str) -> (u32, u32) {
    let mut additions = 0u32;
    let mut deletions = 0u32;
    for line in unified_diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            additions += 1;
        } else if line.starts_with('-') {
            deletions += 1;
        }
    }
    (additions, deletions)
}

/// Infers a syntax-highlighting language tag from a file path extension.
pub fn infer_language_from_path(file_path: &str) -> Option<String> {
    let ext = std::path::Path::new(file_path)
        .extension()
        .and_then(|s| s.to_str())?
        .to_ascii_lowercase();
    let lang = match ext.as_str() {
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" => "python",
        "sql" => "sql",
        "json" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "md" => "markdown",
        "css" | "scss" => "css",
        "html" | "htm" => "html",
        "sh" | "bash" | "zsh" => "bash",
        "go" => "go",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" => "cpp",
        _ => return None,
    };
    Some(lang.to_string())
}

fn parse_tool_status(raw: Option<&str>, default: ToolCallStatus) -> ToolCallStatus {
    match raw.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("pending" | "queued") => ToolCallStatus::Pending,
        Some("in_progress" | "running" | "started") => ToolCallStatus::Running,
        Some("completed" | "succeeded" | "success" | "ok" | "done") => ToolCallStatus::Succeeded,
        Some("failed" | "error" | "cancelled" | "canceled") => ToolCallStatus::Failed,
        _ => default,
    }
}

/// Translates an ACP `session/update` (or `session/request_permission`) notification/request
/// into normalized `taut-protocol` events and [`MessageBlock`]s.
pub fn translate_acp_notification(method: &str, params: &Value, acc: &mut EventAccumulator) {
    if method == "session/request_permission" || method == "approval/request" {
        let approval_id = params
            .get("approvalId")
            .or_else(|| params.get("requestId"))
            .or_else(|| params.get("toolCall").and_then(|t| t.get("toolCallId")))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(new_id);
        let title = params
            .get("title")
            .or_else(|| params.get("toolCall").and_then(|t| t.get("title")))
            .and_then(Value::as_str)
            .unwrap_or("Approve agent action")
            .to_string();
        let description = params
            .get("description")
            .or_else(|| params.get("reason"))
            .and_then(Value::as_str)
            .unwrap_or("The ACP agent requested permission to execute an action.")
            .to_string();
        let action_kind = params
            .get("actionKind")
            .or_else(|| params.get("toolCall").and_then(|t| t.get("kind")))
            .and_then(Value::as_str)
            .unwrap_or("acp_permission")
            .to_string();
        let scope = params
            .get("scope")
            .or_else(|| params.get("path"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        acc.record_approval_request(approval_id, title, description, action_kind, scope);
        return;
    }

    if method != "session/update" {
        return;
    }

    let update = params.get("update").unwrap_or(params);
    let update_kind = update
        .get("sessionUpdate")
        .or_else(|| update.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");

    match update_kind {
        "agent_message_chunk" | "message_chunk" | "text_delta" => {
            if let Some(text) = update
                .get("content")
                .and_then(|c| c.get("text"))
                .or_else(|| update.get("text"))
                .or_else(|| update.get("delta"))
                .and_then(Value::as_str)
            {
                acc.record_text_delta(text);
            }
        }
        "tool_call" | "tool_call_update" => {
            let call_id = update
                .get("toolCallId")
                .or_else(|| update.get("callId"))
                .or_else(|| update.get("id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(new_id);
            let tool_name = update
                .get("toolName")
                .or_else(|| update.get("name"))
                .or_else(|| update.get("kind"))
                .or_else(|| update.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("acp_tool")
                .to_string();
            let default_status = if update_kind == "tool_call" {
                ToolCallStatus::Running
            } else {
                ToolCallStatus::Succeeded
            };
            let status = parse_tool_status(
                update.get("status").and_then(Value::as_str),
                default_status,
            );
            let summary = update
                .get("title")
                .or_else(|| update.get("summary"))
                .and_then(Value::as_str)
                .unwrap_or(&tool_name)
                .to_string();
            let input = update
                .get("rawInput")
                .or_else(|| update.get("input"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            let output = update
                .get("rawOutput")
                .or_else(|| update.get("output"))
                .cloned();
            let duration_ms = update
                .get("durationMs")
                .or_else(|| update.get("duration_ms"))
                .and_then(Value::as_u64);

            acc.record_tool_call(call_id, tool_name, status, summary, input, output, duration_ms);

            // ACP tool call updates can also carry embedded diff content items.
            if let Some(contents) = update.get("content").and_then(Value::as_array) {
                for item in contents {
                    if item.get("type").and_then(Value::as_str) == Some("diff") {
                        extract_acp_diff(item, acc);
                    }
                }
            }
        }
        "diff" | "file_diff" | "code_diff" => {
            extract_acp_diff(update, acc);
        }
        "approval_request" | "permission_request" => {
            let approval_id = update
                .get("approvalId")
                .or_else(|| update.get("id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(new_id);
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Approve action")
                .to_string();
            let description = update
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("Agent requested approval before applying changes.")
                .to_string();
            let action_kind = update
                .get("actionKind")
                .or_else(|| update.get("action_kind"))
                .and_then(Value::as_str)
                .unwrap_or("acp_action")
                .to_string();
            let scope = update
                .get("scope")
                .or_else(|| update.get("path"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            acc.record_approval_request(approval_id, title, description, action_kind, scope);
        }
        "plan" => {
            if let Some(entries) = update.get("entries").and_then(Value::as_array) {
                let lines: Vec<String> = entries
                    .iter()
                    .filter_map(|e| {
                        let content = e.get("content").and_then(Value::as_str)?;
                        let status = e
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("pending");
                        Some(format!("- [{status}] {content}"))
                    })
                    .collect();
                if !lines.is_empty() {
                    acc.record_markdown_block(format!("**Plan**\n{}", lines.join("\n")));
                }
            }
        }
        _ => {}
    }
}

fn extract_acp_diff(node: &Value, acc: &mut EventAccumulator) {
    let file_path = node
        .get("path")
        .or_else(|| node.get("file_path"))
        .or_else(|| node.get("filePath"))
        .and_then(Value::as_str)
        .unwrap_or("patch.diff")
        .to_string();
    let language = node
        .get("language")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);

    let unified_diff = if let Some(diff) = node
        .get("unified_diff")
        .or_else(|| node.get("unifiedDiff"))
        .or_else(|| node.get("diff"))
        .and_then(Value::as_str)
    {
        diff.to_string()
    } else {
        let old_text = node
            .get("oldText")
            .or_else(|| node.get("old_text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let new_text = node
            .get("newText")
            .or_else(|| node.get("new_text"))
            .and_then(Value::as_str)
            .unwrap_or("");
        synthesize_unified_diff(&file_path, old_text, new_text)
    };

    acc.record_code_diff(file_path, language, unified_diff);
}

/// Builds a readable unified diff from `old_text` and `new_text` snippets.
pub fn synthesize_unified_diff(file_path: &str, old_text: &str, new_text: &str) -> String {
    let mut out = format!("--- a/{file_path}\n+++ b/{file_path}\n@@ -1 +1 @@\n");
    for line in old_text.lines() {
        out.push('-');
        out.push_str(line);
        out.push('\n');
    }
    for line in new_text.lines() {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// Translates a single JSONL line from `codex exec --json` into `taut-protocol` events and blocks.
///
/// Returns `Ok(Some(thread_id))` when a session/thread identifier is observed.
pub fn translate_codex_jsonl_line(
    line: &str,
    acc: &mut EventAccumulator,
) -> Result<Option<String>, AgentError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let val: Value = serde_json::from_str(trimmed)?;
    let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
    let mut session_ref = None;

    match event_type {
        "thread.started" => {
            if let Some(tid) = val.get("thread_id").and_then(Value::as_str) {
                session_ref = Some(tid.to_string());
            }
        }
        "item.started" | "item.updated" | "item.completed" => {
            let completed = event_type == "item.completed";
            if let Some(item) = val.get("item") {
                translate_codex_item(item, completed, acc);
            }
        }
        "agent_message" | "message" => {
            if let Some(text) = val
                .get("text")
                .or_else(|| val.get("delta"))
                .and_then(Value::as_str)
            {
                acc.record_text_delta(text);
            }
        }
        "approval.requested" | "approval_request" => {
            let approval_id = val
                .get("approval_id")
                .or_else(|| val.get("id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(new_id);
            let title = val
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Approve Codex action")
                .to_string();
            let description = val
                .get("description")
                .or_else(|| val.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("Codex requested approval to proceed.")
                .to_string();
            let action_kind = val
                .get("action_kind")
                .and_then(Value::as_str)
                .unwrap_or("codex_action")
                .to_string();
            let scope = val
                .get("scope")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            acc.record_approval_request(approval_id, title, description, action_kind, scope);
        }
        "turn.completed" => {
            acc.record_completed(val.get("usage").cloned().unwrap_or_else(|| json!({})));
        }
        "turn.failed" | "error" => {
            let msg = val
                .get("error")
                .and_then(|e| e.get("message").and_then(Value::as_str).or_else(|| e.as_str()))
                .or_else(|| val.get("message").and_then(Value::as_str))
                .unwrap_or("Codex execution failed");
            acc.record_failed(msg);
        }
        _ => {}
    }

    Ok(session_ref)
}

fn translate_codex_item(item: &Value, completed: bool, acc: &mut EventAccumulator) {
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
    let item_id = item
        .get("id")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .unwrap_or_else(new_id);

    match item_type {
        "agent_message" | "message" => {
            if let Some(text) = item.get("text").and_then(Value::as_str) {
                if completed {
                    acc.record_markdown_block(text);
                } else {
                    acc.record_text_delta(text);
                }
            }
        }
        "command_execution" => {
            let command = item
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("shell");
            let exit_code = item.get("exit_code").and_then(Value::as_i64);
            let default_status = if !completed {
                ToolCallStatus::Running
            } else if exit_code.unwrap_or(0) == 0 {
                ToolCallStatus::Succeeded
            } else {
                ToolCallStatus::Failed
            };
            let status = parse_tool_status(
                item.get("status").and_then(Value::as_str),
                default_status,
            );
            let output = item.get("aggregated_output").cloned().or_else(|| {
                item.get("output").cloned()
            });
            let duration_ms = item.get("duration_ms").and_then(Value::as_u64);
            acc.record_tool_call(
                item_id,
                "shell",
                status,
                format!("Run `{command}`"),
                json!({ "command": command }),
                output,
                duration_ms,
            );
        }
        "mcp_tool_call" | "tool_call" | "function_call" => {
            let tool_name = item
                .get("tool")
                .or_else(|| item.get("tool_name"))
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();
            let status = parse_tool_status(
                item.get("status").and_then(Value::as_str),
                if completed {
                    ToolCallStatus::Succeeded
                } else {
                    ToolCallStatus::Running
                },
            );
            let summary = item
                .get("summary")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("Invoke {tool_name}"));
            let input = item
                .get("arguments")
                .or_else(|| item.get("input"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            let output = item
                .get("result")
                .or_else(|| item.get("output"))
                .cloned();
            let duration_ms = item.get("duration_ms").and_then(Value::as_u64);
            acc.record_tool_call(item_id, tool_name, status, summary, input, output, duration_ms);
        }
        "file_change" | "patch" | "diff" => {
            if let Some(changes) = item.get("changes").and_then(Value::as_array) {
                for change in changes {
                    let path = change
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let diff = change
                        .get("diff")
                        .or_else(|| change.get("unified_diff"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let unified = if diff.is_empty() {
                        let kind = change
                            .get("kind")
                            .and_then(Value::as_str)
                            .unwrap_or("update");
                        format!("--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n+{kind}: {path}")
                    } else {
                        diff.to_string()
                    };
                    acc.record_code_diff(path, None, unified);
                }
            } else if let Some(path) = item
                .get("path")
                .or_else(|| item.get("file_path"))
                .and_then(Value::as_str)
            {
                let diff = item
                    .get("unified_diff")
                    .or_else(|| item.get("diff"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                acc.record_code_diff(path, None, diff);
            }

            if item
                .get("requires_approval")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                let scope = item
                    .get("path")
                    .or_else(|| item.get("file_path"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                acc.record_approval_request(
                    item_id,
                    "Approve file changes",
                    "Review and approve the patch generated by Codex.",
                    "file_write",
                    scope,
                );
            }
        }
        "approval_request" => {
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Approve Codex action");
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("Approval required to execute action.");
            let action_kind = item
                .get("action_kind")
                .and_then(Value::as_str)
                .unwrap_or("codex_action");
            let scope = item
                .get("scope")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            acc.record_approval_request(item_id, title, description, action_kind, scope);
        }
        _ => {}
    }
}

/// Translates a single JSONL line from `claude -p --output-format stream-json --verbose`
/// into `taut-protocol` events and blocks.
///
/// Returns `Ok(Some(session_id))` when a Claude session identifier is observed.
pub fn translate_claude_stream_json_line(
    line: &str,
    acc: &mut EventAccumulator,
) -> Result<Option<String>, AgentError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let val: Value = serde_json::from_str(trimmed)?;
    let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
    let session_ref = val
        .get("session_id")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);

    match event_type {
        "system" => {}
        "assistant" => {
            if let Some(content) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(Value::as_array)
            {
                for block in content {
                    translate_claude_content_block(block, acc);
                }
            }
        }
        "user" => {
            if let Some(content) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(Value::as_array)
            {
                for block in content {
                    if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                        let call_id = block
                            .get("tool_use_id")
                            .and_then(Value::as_str)
                            .unwrap_or("tool_result");
                        let is_error = block
                            .get("is_error")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let status = if is_error {
                            ToolCallStatus::Failed
                        } else {
                            ToolCallStatus::Succeeded
                        };
                        let output = block.get("content").cloned();
                        acc.update_tool_call_result(call_id, status, output, None);
                    }
                }
            }
        }
        "content_block_delta" => {
            if let Some(text) = val
                .get("delta")
                .and_then(|d| d.get("text"))
                .and_then(Value::as_str)
            {
                acc.record_text_delta(text);
            }
        }
        "permission_request" | "approval_request" => {
            let approval_id = val
                .get("approval_id")
                .or_else(|| val.get("id"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(new_id);
            let title = val
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Approve Claude Code action")
                .to_string();
            let description = val
                .get("description")
                .or_else(|| val.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("Claude Code requested permission to run a tool.")
                .to_string();
            let action_kind = val
                .get("tool_name")
                .or_else(|| val.get("action_kind"))
                .and_then(Value::as_str)
                .unwrap_or("claude_permission")
                .to_string();
            let scope = val
                .get("scope")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            acc.record_approval_request(approval_id, title, description, action_kind, scope);
        }
        "result" => {
            let is_error = val
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if is_error {
                let err = val
                    .get("result")
                    .and_then(Value::as_str)
                    .unwrap_or("Claude Code execution failed");
                acc.record_failed(err);
            } else {
                if !acc.has_markdown()
                    && let Some(text) = val.get("result").and_then(Value::as_str)
                {
                    acc.record_markdown_block(text);
                }
                acc.record_completed(json!({
                    "subtype": val.get("subtype").cloned().unwrap_or(Value::Null),
                    "duration_ms": val.get("duration_ms").cloned().unwrap_or(Value::Null),
                }));
            }
        }
        _ => {}
    }

    Ok(session_ref)
}

fn translate_claude_content_block(block: &Value, acc: &mut EventAccumulator) {
    let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
    match block_type {
        "text" => {
            if let Some(text) = block.get("text").and_then(Value::as_str) {
                acc.record_markdown_block(text);
            }
        }
        "tool_use" => {
            let call_id = block
                .get("id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .unwrap_or_else(new_id);
            let tool_name = block
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("claude_tool")
                .to_string();
            let input = block
                .get("input")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let summary = format!("Invoke {tool_name}");

            acc.record_tool_call(
                call_id.clone(),
                tool_name.clone(),
                ToolCallStatus::Running,
                summary,
                input.clone(),
                None,
                None,
            );

            // Translate Edit / Write tool invocations into CodeDiff blocks when file content is present.
            if matches!(tool_name.as_str(), "Edit" | "Write" | "MultiEdit")
                && let Some(file_path) = input
                    .get("file_path")
                    .or_else(|| input.get("path"))
                    .and_then(Value::as_str)
            {
                let old_str = input
                    .get("old_string")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let new_str = input
                    .get("new_string")
                    .or_else(|| input.get("content"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !old_str.is_empty() || !new_str.is_empty() {
                    let unified = synthesize_unified_diff(file_path, old_str, new_str);
                    acc.record_code_diff(file_path, None, unified);
                }
            }

            if input
                .get("requires_approval")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                let scope = input
                    .get("file_path")
                    .or_else(|| input.get("path"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                acc.record_approval_request(
                    call_id,
                    format!("Approve {tool_name}"),
                    format!("Claude Code requested approval to run {tool_name}."),
                    tool_name,
                    scope,
                );
            }
        }
        _ => {}
    }
}
