use async_trait::async_trait;
use serde_json::json;
use taut_protocol::{AgentHarnessKind, ToolCallStatus, new_id};

use crate::acp::AcpClient;
use crate::error::AgentError;
use crate::harness::{
    AgentHarness, AgentInvocation, AgentOutput, resolve_binary, split_command_line,
};
use crate::translator::EventAccumulator;

/// First-party T3 Code harness supporting ACP stdio/HTTP execution and structured UI customization
/// action proposals (`update_ui_profile` tool calls + diff & approval cards).
#[derive(Debug, Clone, Default)]
pub struct T3CodeHarness {
    acp: AcpClient,
}

impl T3CodeHarness {
    pub fn new() -> Self {
        Self {
            acp: AcpClient::new(),
        }
    }

    pub fn with_acp_client(acp: AcpClient) -> Self {
        Self { acp }
    }

    /// Returns true if the user prompt requests a UI theme, layout, or CSS customization.
    pub fn is_ui_customization_prompt(prompt: &str) -> bool {
        let lower = prompt.to_ascii_lowercase();
        [
            "theme",
            "css",
            "layout",
            "sidebar",
            "thread width",
            "ui profile",
            "ui_profile",
            "dark mode",
            "light mode",
            "accent",
            "palette",
            "compact",
            "restyle",
            "colors",
            "tokens",
        ]
        .iter()
        .any(|kw| lower.contains(kw))
    }

    /// Emits a structured `update_ui_profile` tool proposal, CSS diff, and approval card.
    pub fn emit_ui_profile_proposal(prompt: &str, acc: &mut EventAccumulator) {
        let lower = prompt.to_ascii_lowercase();
        let (theme_name, bg_token, accent_token, sidebar_width, thread_width) =
            if lower.contains("light") {
                ("taut-paper-light", "#fafaf9", "#2563eb", 256u32, 384u32)
            } else if lower.contains("compact") {
                ("taut-compact-dark", "#111318", "#38bdf8", 224u32, 340u32)
            } else {
                ("taut-midnight", "#0d1117", "#7c3aed", 264u32, 392u32)
            };

        let custom_css = format!(
            ":root {{\n  --taut-bg: {bg_token};\n  --taut-accent: {accent_token};\n  --taut-sidebar-width: {sidebar_width}px;\n}}"
        );

        let tool_input = json!({
            "theme_name": theme_name,
            "theme_tokens": {
                "--taut-bg": bg_token,
                "--taut-accent": accent_token,
            },
            "custom_css": custom_css,
            "sidebar_width": sidebar_width,
            "thread_width": thread_width,
        });

        let unified_diff = format!(
            "--- a/ui-profile.css\n+++ b/ui-profile.css\n@@ -1,4 +1,5 @@\n :root {{\n-  --taut-bg: #1a1d21;\n-  --taut-accent: #1264a3;\n+  --taut-bg: {bg_token};\n+  --taut-accent: {accent_token};\n+  --taut-sidebar-width: {sidebar_width}px;\n }}"
        );

        acc.record_markdown_block(format!(
            "**T3 Code UI Customization Proposal**\n\nPrepared a `{theme_name}` UI profile update for your request: *\"{prompt}\"*.\nReview the diff and approve to apply via `update_ui_profile`."
        ));

        acc.record_tool_call(
            new_id(),
            "update_ui_profile",
            ToolCallStatus::Pending,
            format!("Propose UI profile `{theme_name}` (sidebar {sidebar_width}px, thread {thread_width}px)"),
            tool_input,
            None,
            Some(4),
        );

        acc.record_code_diff("ui-profile.css", Some("css".to_string()), unified_diff);

        acc.record_approval_request(
            new_id(),
            format!("Apply UI profile `{theme_name}`"),
            format!(
                "Update workspace theme tokens, custom CSS, sidebar width ({sidebar_width}px), and thread width ({thread_width}px)."
            ),
            "update_ui_profile",
            Some("workspace:ui_profile".to_string()),
        );
    }
}

#[async_trait]
impl AgentHarness for T3CodeHarness {
    fn kind(&self) -> AgentHarnessKind {
        AgentHarnessKind::T3Code
    }

    fn name(&self) -> &'static str {
        "t3_code"
    }

    async fn execute(&self, invocation: AgentInvocation) -> Result<AgentOutput, AgentError> {
        let mut acc = EventAccumulator::new(invocation.run.id.clone());
        acc.record_started(
            AgentHarnessKind::T3Code,
            json!({
                "model": invocation.config.model,
                "command": invocation.config.command,
                "endpoint_url": invocation.config.endpoint_url,
            }),
        );

        // 1. Live ACP stdio execution when configured and binary exists.
        if let Some(cmd_str) = invocation.config.command.as_deref()
            && let Some((program, args)) = split_command_line(cmd_str)
            && resolve_binary(&program).is_some()
        {
            let session_ref = self
                .acp
                .execute_stdio(&program, &args, &invocation, &mut acc)
                .await?;
            return Ok(acc.finish(session_ref));
        }

        // 2. Live ACP HTTP JSON-RPC execution when `endpoint_url` is configured.
        if let Some(endpoint_url) = invocation.config.endpoint_url.as_deref() {
            let session_ref = self
                .acp
                .execute_http(endpoint_url, &invocation, &mut acc)
                .await?;
            return Ok(acc.finish(session_ref));
        }

        // 3. Structured local proposal mode: UI customization or workspace change proposal.
        if Self::is_ui_customization_prompt(&invocation.run.prompt) {
            Self::emit_ui_profile_proposal(&invocation.run.prompt, &mut acc);
        } else {
            acc.record_tool_call(
                new_id(),
                "t3_workspace_analyze",
                ToolCallStatus::Succeeded,
                "Analyzed prompt in T3 Code local mode",
                json!({
                    "prompt": invocation.run.prompt,
                    "context_count": invocation.context_messages.len(),
                }),
                Some(json!({ "status": "ready", "requires_approval": true })),
                Some(5),
            );
            acc.record_markdown_block(format!(
                "**T3 Code (Local Proposal Mode)**\n\nReady to execute request: *\"{}\"*.\nConnect a T3 Code ACP endpoint or command for live multi-file execution.",
                invocation.run.prompt
            ));
            acc.record_code_diff(
                "packages/ui/src/theme.css",
                Some("css".to_string()),
                "--- a/packages/ui/src/theme.css\n+++ b/packages/ui/src/theme.css\n@@ -1,2 +1,3 @@\n :root {\n   --radius: 8px;\n+  --taut-focus-ring: #7c3aed;\n }",
            );
            acc.record_approval_request(
                new_id(),
                "Approve T3 Code workspace action",
                "Allow T3 Code to apply the proposed patch to the local workspace.",
                "t3_apply_patch",
                Some("packages/ui/src/theme.css".to_string()),
            );
        }

        Ok(acc.finish(Some(format!("t3-local-{}", invocation.run.id))))
    }
}
