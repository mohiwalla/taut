use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::domain::*;
use crate::ids::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientWsMessage {
    Authenticate {
        token: String,
    },
    SyncFrom {
        after_seq: i64,
    },
    Typing {
        channel_id: ChannelId,
        thread_root_id: Option<MessageId>,
    },
    Ping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerWsMessage {
    Authenticated {
        principal_id: PrincipalId,
        workspace_id: WorkspaceId,
        latest_seq: i64,
    },
    Event {
        envelope: SyncEnvelope,
    },
    Typing {
        channel_id: ChannelId,
        thread_root_id: Option<MessageId>,
        principal_id: PrincipalId,
    },
    Pong,
    Error {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SyncEnvelope {
    pub seq: i64,
    pub workspace_id: WorkspaceId,
    pub timestamp: DateTime<Utc>,
    pub event: SyncEvent,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SyncEvent {
    ChannelCreated {
        channel: Channel,
    },
    ChannelUpdated {
        channel: Channel,
    },
    ChannelDeleted {
        channel_id: ChannelId,
        strategy: ChannelDeleteStrategy,
        affected_channel_ids: Vec<ChannelId>,
    },
    MessageCreated {
        message: Message,
    },
    MessageUpdated {
        message: Message,
    },
    MessageDeleted {
        message_id: MessageId,
        channel_id: ChannelId,
        thread_root_id: Option<MessageId>,
        purged: bool,
    },
    ReactionUpdated {
        message_id: MessageId,
        channel_id: ChannelId,
        reactions: Vec<ReactionSummary>,
    },
    PrincipalUpdated {
        principal: Principal,
    },
    AgentRunUpdated {
        run: AgentRun,
    },
    AgentRunEventAdded {
        event: AgentRunEvent,
    },
    UiProfileUpdated {
        profile: UiProfile,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_rich_message_blocks_and_sync_envelope() {
        let now = Utc::now();
        let msg = Message {
            id: new_id(),
            workspace_id: "ws_1".into(),
            channel_id: "ch_1".into(),
            thread_root_id: None,
            author_id: "agent_codex".into(),
            seq: 42,
            client_nonce: Some("nonce-1".into()),
            blocks: vec![
                MessageBlock::Markdown {
                    text: "Proposed patch for FTS5 query:".into(),
                },
                MessageBlock::CodeDiff {
                    file_path: "crates/taut-core/src/db.rs".into(),
                    language: Some("rust".into()),
                    unified_diff: "+SELECT * FROM messages_fts".into(),
                    additions: 1,
                    deletions: 0,
                },
                MessageBlock::ApprovalCard {
                    run_id: "run_1".into(),
                    approval_id: "appr_1".into(),
                    title: "Apply patch".into(),
                    description: "Write 1 file to workspace".into(),
                    action_kind: "file_write".into(),
                    scope: Some("crates/taut-core/src/db.rs".into()),
                    status: ApprovalStatus::Pending,
                    decided_by: None,
                    decided_at: None,
                },
            ],
            reactions: vec![],
            reply_count: 0,
            latest_reply_at: None,
            edited_at: None,
            created_at: now,
        };
        let env = SyncEnvelope {
            seq: 42,
            workspace_id: "ws_1".into(),
            timestamp: now,
            event: SyncEvent::MessageCreated { message: msg },
        };
        let json = serde_json::to_string(&env).unwrap();
        let decoded: SyncEnvelope = serde_json::from_str(&json).unwrap();
        assert_eq!(env, decoded);
    }
}
