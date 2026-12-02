use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use taut_protocol::{AgentHarnessKind, ToolCallStatus, new_id};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use crate::error::AgentError;
use crate::harness::{
    AgentHarness, AgentInvocation, AgentOutput, resolve_binary, split_command_line,
};
use crate::translator::{EventAccumulator, translate_codex_jsonl_line};

const DEFAULT_CODEX_TIMEOUT: Duration = Duration::from_secs(120);

/// First-party OpenAI Codex CLI harness (`codex exec --json ...`) with graceful local fallback.
#[derive(Debug, Clone)]
pub struct CodexHarness {
    timeout: Duration,
}

impl Default for CodexHarness {
    fn default() -> Self {
        Self::new()
    }
}

impl CodexHarness {
    pub fn new() -> Self {
        Self {
            timeout: DEFAULT_CODEX_TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    async fn run_cli(
        &self,
        program: &str,
        extra_args: &[String],
        invocation: &AgentInvocation,
        acc: &mut EventAccumulator,
    ) -> Result<Option<String>, AgentError> {
        let mut args = extra_args.to_vec();
        if !args.iter().any(|a| a == "exec") {
            args.push("exec".to_string());
        }
        if !args.iter().any(|a| a == "--json") {
            args.push("--json".to_string());
        }
        if let Some(model) = invocation.config.model.as_deref()
            && !args.iter().any(|a| a == "--model" || a == "-m")
        {
            args.push("--model".to_string());
            args.push(model.to_string());
        }
        args.push(invocation.build_prompt_with_context());

        let mut cmd = Command::new(program);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if let Some(dir) = &invocation.working_dir {
            cmd.current_dir(dir);
        }
        if let Some(endpoint) = &invocation.mcp_endpoint {
            cmd.env("TAUT_MCP_ENDPOINT", endpoint);
        }
        if let Some(token) = &invocation.mcp_token {
            cmd.env("TAUT_MCP_TOKEN", token);
        }

        let mut child = cmd.spawn().map_err(|source| AgentError::ProcessSpawn {
            command: program.to_string(),
            source,
        })?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AgentError::Protocol("failed to capture codex stdout".into()))?;
        let mut stderr_pipe = child.stderr.take();

        let mut lines = BufReader::new(stdout).lines();
        let mut session_ref: Option<String> = None;

        let read_fut = async {
            while let Some(line) = lines.next_line().await? {
                if let Ok(Some(sid)) = translate_codex_jsonl_line(&line, acc) {
                    session_ref = Some(sid);
                }
            }
            Ok::<(), AgentError>(())
        };

        tokio::time::timeout(self.timeout, read_fut)
            .await
            .map_err(|_| AgentError::Timeout("timed out waiting for codex CLI output".into()))??;

        let status = tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .map_err(|_| AgentError::Timeout("timed out waiting for codex CLI exit".into()))??;

        if !status.success() {
            let mut stderr = String::new();
            if let Some(mut err_reader) = stderr_pipe.take() {
                let _ = err_reader.read_to_string(&mut stderr).await;
            }
            return Err(AgentError::ProcessFailed {
                command: program.to_string(),
                code: status.code(),
                stderr: stderr.trim().to_string(),
            });
        }

        Ok(session_ref)
    }
}

#[async_trait]
impl AgentHarness for CodexHarness {
    fn kind(&self) -> AgentHarnessKind {
        AgentHarnessKind::Codex
    }

    fn name(&self) -> &'static str {
        "codex"
    }

    async fn execute(&self, invocation: AgentInvocation) -> Result<AgentOutput, AgentError> {
        let mut acc = EventAccumulator::new(invocation.run.id.clone());
        acc.record_started(
            AgentHarnessKind::Codex,
            json!({
                "model": invocation.config.model,
                "command": invocation.config.command,
            }),
        );

        if let Some(cmd_str) = invocation.config.command.as_deref()
            && let Some((program, extra_args)) = split_command_line(cmd_str)
            && resolve_binary(&program).is_some()
        {
            let session_ref = self
                .run_cli(&program, &extra_args, &invocation, &mut acc)
                .await?;
            return Ok(acc.finish(session_ref));
        }

        // Graceful local status/demo card when `codex` CLI is absent or not configured.
        let reason = match invocation.config.command.as_deref() {
            Some(cmd) => format!("Configured Codex binary `{cmd}` was not found on PATH."),
            None => "Local `codex` CLI is not configured on this agent (running in local preview mode).".to_string(),
        };
        let model = invocation
            .config
            .model
            .clone()
            .unwrap_or_else(|| "gpt-5-codex".to_string());

        acc.record_tool_call(
            new_id(),
            "codex_cli_probe",
            ToolCallStatus::Succeeded,
            "Checked local Codex CLI availability",
            json!({
                "command": invocation.config.command,
                "model": model,
            }),
            Some(json!({
                "available": false,
                "mode": "local_fallback",
                "reason": reason,
            })),
            Some(2),
        );
        acc.record_markdown_block(format!(
            "**Codex (Local Fallback)**\n\n{reason}\n\nConfigure `command: \"codex\"` with the Codex CLI installed locally to stream live `codex exec --json` events.\n\n**Prompt:** {}",
            invocation.run.prompt
        ));

        Ok(acc.finish(Some(format!("codex-fallback-{}", invocation.run.id))))
    }
}
