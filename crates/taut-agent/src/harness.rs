use std::path::{Path, PathBuf};

use async_trait::async_trait;
use taut_protocol::{
    AgentConfig, AgentHarnessKind, AgentRun, AgentRunEvent, AgentRunStatus, Message, MessageBlock,
    extract_blocks_plain_text,
};

use crate::error::AgentError;

/// Protocol-first invocation payload passed to every [`AgentHarness`].
#[derive(Debug, Clone)]
pub struct AgentInvocation {
    pub run: AgentRun,
    pub config: AgentConfig,
    pub context_messages: Vec<Message>,
    pub mcp_endpoint: Option<String>,
    pub mcp_token: Option<String>,
    pub working_dir: Option<PathBuf>,
}

impl AgentInvocation {
    /// Builds a single prompt string combining recent thread/channel context with the run prompt.
    pub fn build_prompt_with_context(&self) -> String {
        if self.context_messages.is_empty() {
            return self.run.prompt.clone();
        }

        let mut lines = Vec::with_capacity(self.context_messages.len() + 3);
        lines.push("Recent channel context:".to_string());
        for msg in &self.context_messages {
            let text = extract_blocks_plain_text(&msg.blocks);
            if !text.trim().is_empty() {
                lines.push(format!("[{}]: {}", msg.author_id, text.trim()));
            }
        }
        lines.push(String::new());
        lines.push(format!("User request:\n{}", self.run.prompt));
        lines.join("\n")
    }
}

/// Structured result emitted by an [`AgentHarness`] execution.
#[derive(Debug, Clone)]
pub struct AgentOutput {
    pub blocks: Vec<MessageBlock>,
    pub events: Vec<AgentRunEvent>,
    pub status: AgentRunStatus,
    pub session_ref: Option<String>,
}

/// Core protocol-first abstraction implemented by all first-party and ACP agent harnesses.
#[async_trait]
pub trait AgentHarness: Send + Sync {
    fn kind(&self) -> AgentHarnessKind;
    fn name(&self) -> &'static str;
    async fn execute(&self, invocation: AgentInvocation) -> Result<AgentOutput, AgentError>;
}

/// Splits a simple command string into `(program, args)` honoring single and double quotes.
pub fn split_command_line(input: &str) -> Option<(String, Vec<String>)> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && !in_single {
            escaped = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if ch.is_whitespace() && !in_single && !in_double {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }

    if !current.is_empty() {
        parts.push(current);
    }

    let mut iter = parts.into_iter();
    let program = iter.next()?;
    let args = iter.collect();
    Some((program, args))
}

/// Resolves a binary name or explicit path on the local host.
pub fn resolve_binary(program: &str) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.components().count() > 1 {
        return is_executable_file(path).then(|| path.to_path_buf());
    }

    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(program);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = dir.join(format!("{program}.{ext}"));
                if is_executable_file(&with_ext) {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}
