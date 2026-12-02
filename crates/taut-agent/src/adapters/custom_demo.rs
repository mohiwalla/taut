use async_trait::async_trait;
use serde_json::json;
use taut_protocol::{AgentHarnessKind, ToolCallStatus};

use crate::error::AgentError;
use crate::harness::{AgentHarness, AgentInvocation, AgentOutput};
use crate::translator::EventAccumulator;

/// Deterministic zero-dependency local demo harness emitting realistic `Markdown`,
/// `AgentToolCall`, `CodeDiff`, and `ApprovalCard` blocks for offline demos and tests.
#[derive(Debug, Clone, Default)]
pub struct CustomDemoHarness;

impl CustomDemoHarness {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl AgentHarness for CustomDemoHarness {
    fn kind(&self) -> AgentHarnessKind {
        AgentHarnessKind::Custom
    }

    fn name(&self) -> &'static str {
        "custom_demo"
    }

    async fn execute(&self, invocation: AgentInvocation) -> Result<AgentOutput, AgentError> {
        let mut acc = EventAccumulator::new(invocation.run.id.clone());
        acc.record_started(
            AgentHarnessKind::Custom,
            json!({
                "mode": "deterministic_demo",
                "context_messages": invocation.context_messages.len(),
            }),
        );

        let call_id = format!("demo-call-{}", invocation.run.id);
        let approval_id = format!("demo-approval-{}", invocation.run.id);

        acc.record_tool_call(
            call_id,
            "search_workspace",
            ToolCallStatus::Succeeded,
            format!("Scanned workspace for \"{}\"", invocation.run.prompt),
            json!({
                "query": invocation.run.prompt,
                "channel_id": invocation.run.channel_id,
                "context_messages": invocation.context_messages.len(),
            }),
            Some(json!({
                "matches": ["crates/taut-core/src/search.rs"],
                "elapsed_ms": 12,
            })),
            Some(12),
        );

        acc.record_markdown_block(format!(
            "Analyzed your request (**{}**) across {} context message(s) and drafted a candidate patch below.",
            invocation.run.prompt,
            invocation.context_messages.len()
        ));

        acc.record_code_diff(
            "crates/taut-core/src/search.rs",
            Some("rust".to_string()),
            "--- a/crates/taut-core/src/search.rs\n+++ b/crates/taut-core/src/search.rs\n@@ -12,4 +12,6 @@\n pub fn build_fts_query(raw: &str) -> String {\n-    raw.trim().to_string()\n+    let cleaned = raw.trim().replace('\"', \"\");\n+    format!(\"\\\"{cleaned}\\\"*\")\n }",
        );

        acc.record_approval_request(
            approval_id,
            "Apply proposed patch",
            "Write 1 modified file (crates/taut-core/src/search.rs) to the local workspace.",
            "apply_patch",
            Some("crates/taut-core/src/search.rs".to_string()),
        );

        Ok(acc.finish(Some(format!("custom-demo-{}", invocation.run.id))))
    }
}
