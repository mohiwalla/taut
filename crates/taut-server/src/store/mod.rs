pub mod memory;
pub mod postgres;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use taut_protocol::*;

use crate::error::ServerResult;

#[derive(Debug, Clone)]
pub struct HumanAccountRecord {
    pub id: String,
    pub principal_id: PrincipalId,
    pub workspace_id: WorkspaceId,
    pub email: String,
    pub password_hash: Option<String>,
    pub oidc_provider: Option<String>,
    pub oidc_subject: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SessionContext {
    pub token: String,
    pub principal: Principal,
    pub workspace: Workspace,
}

#[async_trait]
pub trait Store: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    async fn register_human(
        &self,
        email: &str,
        password_hash: &str,
        display_name: &str,
        handle: Option<&str>,
        workspace_name: Option<&str>,
        server_url: &str,
        session_token: &str,
    ) -> ServerResult<(AuthResponse, Vec<SyncEnvelope>)>;

    async fn find_human_by_email(&self, email: &str) -> ServerResult<Option<HumanAccountRecord>>;

    async fn create_session(
        &self,
        principal_id: &str,
        workspace_id: &str,
        session_token: &str,
    ) -> ServerResult<AuthResponse>;

    async fn get_session(&self, session_token: &str) -> ServerResult<Option<SessionContext>>;

    async fn create_magic_link(
        &self,
        email: &str,
        token: &str,
        expires_at: DateTime<Utc>,
    ) -> ServerResult<()>;

    async fn consume_magic_link(&self, token: &str) -> ServerResult<Option<String>>;

    async fn ensure_human_by_email(
        &self,
        email: &str,
        server_url: &str,
        session_token: &str,
    ) -> ServerResult<(AuthResponse, Vec<SyncEnvelope>)>;

    #[allow(clippy::too_many_arguments)]
    async fn upsert_oidc_account(
        &self,
        provider: &str,
        subject: &str,
        email: &str,
        display_name: &str,
        avatar_url: Option<&str>,
        server_url: &str,
        session_token: &str,
    ) -> ServerResult<(AuthResponse, Vec<SyncEnvelope>)>;

    async fn get_workspace(&self, workspace_id: &str) -> ServerResult<Option<Workspace>>;

    async fn list_channels(&self, workspace_id: &str) -> ServerResult<Vec<Channel>>;

    async fn get_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
    ) -> ServerResult<Option<Channel>>;

    async fn create_channel(
        &self,
        workspace_id: &str,
        creator_id: &str,
        req: CreateChannelRequest,
    ) -> ServerResult<(Channel, Vec<SyncEnvelope>)>;

    async fn move_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        new_parent_id: Option<&str>,
    ) -> ServerResult<(Channel, Vec<SyncEnvelope>)>;

    async fn delete_channel(
        &self,
        workspace_id: &str,
        channel_id: &str,
        strategy: ChannelDeleteStrategy,
    ) -> ServerResult<(Vec<ChannelId>, Vec<SyncEnvelope>)>;

    async fn list_messages(
        &self,
        workspace_id: &str,
        channel_id: &str,
        query: ListMessagesQuery,
    ) -> ServerResult<Vec<Message>>;

    async fn get_message(
        &self,
        workspace_id: &str,
        message_id: &str,
    ) -> ServerResult<Option<Message>>;

    async fn send_message(
        &self,
        workspace_id: &str,
        author_id: &str,
        req: SendMessageRequest,
    ) -> ServerResult<(Message, Vec<SyncEnvelope>)>;

    async fn edit_message(
        &self,
        workspace_id: &str,
        editor_id: &str,
        message_id: &str,
        blocks: Vec<MessageBlock>,
    ) -> ServerResult<(Message, Vec<SyncEnvelope>)>;

    async fn list_message_revisions(
        &self,
        workspace_id: &str,
        message_id: &str,
    ) -> ServerResult<Vec<MessageRevision>>;

    async fn delete_message(
        &self,
        workspace_id: &str,
        actor_id: &str,
        message_id: &str,
    ) -> ServerResult<(bool, Vec<SyncEnvelope>)>;

    async fn toggle_reaction(
        &self,
        workspace_id: &str,
        principal_id: &str,
        message_id: &str,
        emoji: &str,
    ) -> ServerResult<(Message, Vec<SyncEnvelope>)>;

    async fn search_messages(
        &self,
        workspace_id: &str,
        query: SearchQuery,
    ) -> ServerResult<Vec<SearchHit>>;

    async fn create_attachment(&self, record: AttachmentRecord) -> ServerResult<AttachmentRecord>;

    async fn get_attachment_by_id(
        &self,
        attachment_id: &str,
    ) -> ServerResult<Option<AttachmentRecord>>;

    async fn register_agent(
        &self,
        workspace_id: &str,
        owner_id: &str,
        req: RegisterAgentRequest,
    ) -> ServerResult<((Principal, AgentConfig), Vec<SyncEnvelope>)>;

    async fn start_agent_run(
        &self,
        workspace_id: &str,
        triggered_by: &str,
        req: StartAgentRunRequest,
    ) -> ServerResult<(AgentRun, Vec<SyncEnvelope>)>;

    async fn decide_approval(
        &self,
        workspace_id: &str,
        decided_by: &str,
        req: ApprovalDecisionRequest,
    ) -> ServerResult<(Option<Message>, Vec<SyncEnvelope>)>;

    async fn get_ui_profile(
        &self,
        workspace_id: &str,
        principal_id: &str,
    ) -> ServerResult<UiProfile>;

    async fn update_ui_profile(
        &self,
        workspace_id: &str,
        principal_id: &str,
        req: UpdateUiProfileRequest,
    ) -> ServerResult<(UiProfile, Vec<SyncEnvelope>)>;

    async fn sync_pull(
        &self,
        workspace_id: &str,
        principal_id: &str,
        after_seq: i64,
        limit: u32,
    ) -> ServerResult<SyncPullResponse>;

    async fn list_events_after(
        &self,
        workspace_id: &str,
        after_seq: i64,
        limit: u32,
    ) -> ServerResult<Vec<SyncEnvelope>>;

    async fn latest_seq(&self, workspace_id: &str) -> ServerResult<i64>;
}
