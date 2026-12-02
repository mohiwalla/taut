use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use chrono::Utc;
use serde_json::json;
use taut_protocol::{
    AgentConfig, AgentHarnessKind, AgentRun, AgentRunEvent, AgentRunEventKind, AgentRunId,
    AgentRunStatus, ApprovalDecisionRequest, ApprovalStatus, Message, MessageBlock, Principal,
    PrincipalId, PrincipalKind, StartAgentRunRequest, new_id,
};

use crate::acp::AcpHarness;
use crate::adapters::{ClaudeCodeHarness, CodexHarness, CustomDemoHarness, T3CodeHarness};
use crate::error::AgentError;
use crate::harness::{AgentHarness, AgentInvocation, AgentOutput};

#[derive(Debug, Clone)]
struct StoredRun {
    run: AgentRun,
    blocks: Vec<MessageBlock>,
    events: Vec<AgentRunEvent>,
    approvals: HashMap<String, ApprovalStatus>,
}

struct DaemonInner {
    harnesses: RwLock<HashMap<AgentHarnessKind, Arc<dyn AgentHarness>>>,
    configs: RwLock<HashMap<PrincipalId, AgentConfig>>,
    runs: RwLock<HashMap<AgentRunId, StoredRun>>,
    mcp_endpoint: RwLock<Option<String>>,
    mcp_token: RwLock<Option<String>>,
    working_dir: RwLock<Option<PathBuf>>,
}

/// Thread-safe local-paired agent daemon managing harness registration, agent configs,
/// `@agent` mention detection, run execution, and approval decisions.
#[derive(Clone)]
pub struct LocalAgentDaemon {
    inner: Arc<DaemonInner>,
}

impl Default for LocalAgentDaemon {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalAgentDaemon {
    /// Creates a new daemon pre-registered with all built-in harnesses:
    /// ACP, Codex, T3 Code, Claude Code, and Custom Demo.
    pub fn new() -> Self {
        let mut harnesses: HashMap<AgentHarnessKind, Arc<dyn AgentHarness>> = HashMap::new();
        let builtins: Vec<Arc<dyn AgentHarness>> = vec![
            Arc::new(AcpHarness::new()),
            Arc::new(CodexHarness::new()),
            Arc::new(T3CodeHarness::new()),
            Arc::new(ClaudeCodeHarness::new()),
            Arc::new(CustomDemoHarness::new()),
        ];
        for harness in builtins {
            harnesses.insert(harness.kind(), harness);
        }

        Self {
            inner: Arc::new(DaemonInner {
                harnesses: RwLock::new(harnesses),
                configs: RwLock::new(HashMap::new()),
                runs: RwLock::new(HashMap::new()),
                mcp_endpoint: RwLock::new(None),
                mcp_token: RwLock::new(None),
                working_dir: RwLock::new(None),
            }),
        }
    }

    /// Registers or replaces a harness implementation for its [`AgentHarnessKind`].
    pub fn register_harness(&self, harness: Arc<dyn AgentHarness>) {
        if let Ok(mut guard) = self.inner.harnesses.write() {
            guard.insert(harness.kind(), harness);
        }
    }

    /// Configures the default MCP endpoint and optional bearer token forwarded to agent runs.
    pub fn set_mcp_config(&self, endpoint: Option<String>, token: Option<String>) {
        if let Ok(mut ep) = self.inner.mcp_endpoint.write() {
            *ep = endpoint;
        }
        if let Ok(mut tok) = self.inner.mcp_token.write() {
            *tok = token;
        }
    }

    /// Configures the default working directory forwarded to local-paired agent harnesses.
    pub fn set_working_dir(&self, working_dir: Option<PathBuf>) {
        if let Ok(mut wd) = self.inner.working_dir.write() {
            *wd = working_dir;
        }
    }

    /// Registers or updates an [`AgentConfig`] keyed by `principal_id`.
    pub fn register_config(&self, config: AgentConfig) {
        if let Ok(mut guard) = self.inner.configs.write() {
            guard.insert(config.principal_id.clone(), config);
        }
    }

    /// Returns all registered [`AgentConfig`] entries sorted by `principal_id`.
    pub fn list_configs(&self) -> Vec<AgentConfig> {
        let mut list: Vec<AgentConfig> = self
            .inner
            .configs
            .read()
            .map(|guard| guard.values().cloned().collect())
            .unwrap_or_default();
        list.sort_by(|a, b| a.principal_id.cmp(&b.principal_id));
        list
    }

    /// Detects `@handle` mentions of agent principals in message text, preserving first-mention
    /// order and ignoring email addresses or human principals.
    pub fn detect_mentions(text: &str, agents: &[Principal]) -> Vec<PrincipalId> {
        let mut handle_to_id: HashMap<String, PrincipalId> = HashMap::new();
        for principal in agents {
            if principal.kind != PrincipalKind::Agent {
                continue;
            }
            let normalized = principal
                .handle
                .trim()
                .trim_start_matches('@')
                .to_ascii_lowercase();
            if !normalized.is_empty() {
                handle_to_id.insert(normalized, principal.id.clone());
            }
        }

        if handle_to_id.is_empty() {
            return Vec::new();
        }

        let mut matched = Vec::new();
        let mut seen = HashSet::new();
        let bytes = text.as_bytes();
        let mut idx = 0usize;

        while idx < bytes.len() {
            if bytes[idx] == b'@' {
                // Skip email-like occurrences such as `alice@codex.dev`.
                let preceded_by_word = idx > 0 && {
                    let prev = bytes[idx - 1];
                    prev.is_ascii_alphanumeric() || prev == b'_' || prev == b'.'
                };

                if !preceded_by_word {
                    let start = idx + 1;
                    let mut end = start;
                    while end < bytes.len() {
                        let b = bytes[end];
                        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                            end += 1;
                        } else {
                            break;
                        }
                    }

                    if end > start {
                        let candidate = text[start..end].to_ascii_lowercase();
                        if let Some(principal_id) = handle_to_id.get(&candidate)
                            && seen.insert(principal_id.clone())
                        {
                            matched.push(principal_id.clone());
                        }
                        idx = end;
                        continue;
                    }
                }
            }
            idx += 1;
        }

        matched
    }

    /// Starts and executes an agent run against the matching [`AgentHarness`], recording the run,
    /// its emitted blocks/events, and any pending approval cards.
    pub async fn start_run(
        &self,
        req: StartAgentRunRequest,
        workspace_id: String,
        triggered_by: String,
        config: Option<AgentConfig>,
        context_messages: Vec<Message>,
    ) -> Result<(AgentRun, AgentOutput), AgentError> {
        let resolved_config = match config {
            Some(cfg) => cfg,
            None => self
                .inner
                .configs
                .read()
                .ok()
                .and_then(|guard| guard.get(&req.agent_id).cloned())
                .ok_or_else(|| AgentError::AgentNotConfigured(req.agent_id.clone()))?,
        };

        let harness = self
            .inner
            .harnesses
            .read()
            .ok()
            .and_then(|guard| guard.get(&resolved_config.harness).cloned())
            .ok_or(AgentError::HarnessNotFound(resolved_config.harness))?;

        let now = Utc::now();
        let run = AgentRun {
            id: new_id(),
            workspace_id,
            agent_id: req.agent_id,
            channel_id: req.channel_id,
            thread_root_id: req.thread_root_id,
            triggered_by,
            execution_mode: resolved_config.execution_mode,
            harness: resolved_config.harness,
            status: AgentRunStatus::Running,
            harness_session_ref: None,
            prompt: req.prompt,
            created_at: now,
            updated_at: now,
        };

        if let Ok(mut runs) = self.inner.runs.write() {
            runs.insert(
                run.id.clone(),
                StoredRun {
                    run: run.clone(),
                    blocks: Vec::new(),
                    events: Vec::new(),
                    approvals: HashMap::new(),
                },
            );
        }

        let mcp_endpoint = self
            .inner
            .mcp_endpoint
            .read()
            .ok()
            .and_then(|g| g.clone());
        let mcp_token = self.inner.mcp_token.read().ok().and_then(|g| g.clone());
        let working_dir = self.inner.working_dir.read().ok().and_then(|g| g.clone());

        let invocation = AgentInvocation {
            run: run.clone(),
            config: resolved_config,
            context_messages,
            mcp_endpoint,
            mcp_token,
            working_dir,
        };

        match harness.execute(invocation).await {
            Ok(output) => {
                let mut updated_run = run;
                updated_run.status = output.status;
                updated_run.harness_session_ref = output.session_ref.clone();
                updated_run.updated_at = Utc::now();

                let mut approvals = HashMap::new();
                for block in &output.blocks {
                    if let MessageBlock::ApprovalCard {
                        approval_id,
                        status,
                        ..
                    } = block
                    {
                        approvals.insert(approval_id.clone(), *status);
                    }
                }

                if let Ok(mut runs) = self.inner.runs.write() {
                    runs.insert(
                        updated_run.id.clone(),
                        StoredRun {
                            run: updated_run.clone(),
                            blocks: output.blocks.clone(),
                            events: output.events.clone(),
                            approvals,
                        },
                    );
                }

                Ok((updated_run, output))
            }
            Err(err) => {
                if let Ok(mut runs) = self.inner.runs.write()
                    && let Some(stored) = runs.get_mut(&run.id)
                {
                    stored.run.status = AgentRunStatus::Failed;
                    stored.run.updated_at = Utc::now();
                }
                Err(err)
            }
        }
    }

    /// Records a user approval/denial decision on a pending approval card and advances run status.
    pub fn decide_approval(
        &self,
        req: &ApprovalDecisionRequest,
    ) -> Result<ApprovalStatus, AgentError> {
        let mut runs = self
            .inner
            .runs
            .write()
            .map_err(|_| AgentError::Protocol("daemon run store lock poisoned".into()))?;

        let stored = runs
            .get_mut(&req.run_id)
            .ok_or_else(|| AgentError::RunNotFound(req.run_id.clone()))?;

        let current = stored
            .approvals
            .get(&req.approval_id)
            .copied()
            .ok_or_else(|| AgentError::ApprovalNotFound {
                run_id: req.run_id.clone(),
                approval_id: req.approval_id.clone(),
            })?;

        if current != ApprovalStatus::Pending {
            return Err(AgentError::InvalidApprovalState {
                run_id: req.run_id.clone(),
                approval_id: req.approval_id.clone(),
                status: current,
            });
        }

        let new_status = if req.approved {
            ApprovalStatus::Approved
        } else {
            ApprovalStatus::Denied
        };
        let now = Utc::now();

        stored.approvals.insert(req.approval_id.clone(), new_status);

        for block in &mut stored.blocks {
            if let MessageBlock::ApprovalCard {
                approval_id,
                status,
                decided_at,
                ..
            } = block
                && approval_id == &req.approval_id
            {
                *status = new_status;
                *decided_at = Some(now);
            }
        }

        let next_seq = stored.events.last().map(|e| e.seq + 1).unwrap_or(1);
        stored.events.push(AgentRunEvent {
            id: new_id(),
            run_id: req.run_id.clone(),
            seq: next_seq,
            kind: AgentRunEventKind::ApprovalDecided,
            payload: json!({
                "approval_id": req.approval_id,
                "approved": req.approved,
                "status": new_status,
                "comment": req.comment,
            }),
            created_at: now,
        });

        let has_pending = stored
            .approvals
            .values()
            .any(|s| *s == ApprovalStatus::Pending);
        let any_denied = stored
            .approvals
            .values()
            .any(|s| *s == ApprovalStatus::Denied);

        stored.run.status = if has_pending {
            AgentRunStatus::WaitingApproval
        } else if any_denied {
            AgentRunStatus::Cancelled
        } else {
            AgentRunStatus::Completed
        };
        stored.run.updated_at = now;

        Ok(new_status)
    }

    /// Retrieves the latest [`AgentRun`] snapshot by ID.
    pub fn get_run(&self, run_id: &str) -> Option<AgentRun> {
        self.inner
            .runs
            .read()
            .ok()
            .and_then(|guard| guard.get(run_id).map(|s| s.run.clone()))
    }

    /// Returns all recorded [`AgentRunEvent`]s for a run.
    pub fn get_run_events(&self, run_id: &str) -> Option<Vec<AgentRunEvent>> {
        self.inner
            .runs
            .read()
            .ok()
            .and_then(|guard| guard.get(run_id).map(|s| s.events.clone()))
    }

    /// Returns all recorded [`MessageBlock`]s (with updated approval card states) for a run.
    pub fn get_run_blocks(&self, run_id: &str) -> Option<Vec<MessageBlock>> {
        self.inner
            .runs
            .read()
            .ok()
            .and_then(|guard| guard.get(run_id).map(|s| s.blocks.clone()))
    }

    /// Lists all tracked runs sorted newest-first.
    pub fn list_runs(&self) -> Vec<AgentRun> {
        let mut runs: Vec<AgentRun> = self
            .inner
            .runs
            .read()
            .map(|guard| guard.values().map(|s| s.run.clone()).collect())
            .unwrap_or_default();
        runs.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        runs
    }
}
