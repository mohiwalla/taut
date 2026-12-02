use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use taut_protocol::{AgentConfig, Channel, Principal, PrincipalId, UiProfile, Workspace, WorkspaceId};

/// Complete workspace bootstrap snapshot matching `packages/transport/src/types.ts`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkspaceSnapshot {
    pub workspace: Workspace,
    pub current_principal: Principal,
    pub principals: Vec<Principal>,
    pub channels: Vec<Channel>,
    pub agent_configs: Vec<AgentConfig>,
    pub ui_profile: UiProfile,
}

/// Persisted session metadata linking a local workspace to its current principal and optional remote server.
#[derive(Debug, Clone)]
pub struct SessionRecord {
    pub workspace_id: WorkspaceId,
    pub token: String,
    pub server_url: String,
    pub principal_id: PrincipalId,
    pub sync_cursor: i64,
    pub updated_at: DateTime<Utc>,
}

impl SessionRecord {
    pub fn is_remote(&self) -> bool {
        !self.token.is_empty() && !self.server_url.is_empty()
    }
}
