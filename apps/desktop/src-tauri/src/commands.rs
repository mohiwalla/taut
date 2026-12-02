use taut_core::WorkspaceSnapshot;
use taut_protocol::{
    AgentRun, AttachmentRecord, Channel, ChannelDeleteStrategy, CreateChannelRequest, Message,
    MessageBlock, SearchHit, UiProfile, Workspace,
};
use tauri::State;

use crate::state::{
    AppState, ApprovalDecisionInput, ConnectWorkspaceInput, SendMessageInput, StartAgentRunInput,
    UpdateUiProfileInput,
};

#[tauri::command]
pub async fn list_workspaces(state: State<'_, AppState>) -> Result<Vec<Workspace>, String> {
    state.list_workspaces()
}

#[tauri::command]
pub async fn connect_workspace(
    state: State<'_, AppState>,
    input: ConnectWorkspaceInput,
) -> Result<WorkspaceSnapshot, String> {
    state.connect_workspace(input).await
}

#[tauri::command]
pub async fn get_workspace_snapshot(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<WorkspaceSnapshot, String> {
    state.get_workspace_snapshot(&workspace_id)
}

#[tauri::command]
pub async fn list_channels(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<Vec<Channel>, String> {
    state.list_channels(&workspace_id)
}

#[tauri::command]
pub async fn create_channel(
    state: State<'_, AppState>,
    input: CreateChannelRequest,
) -> Result<Channel, String> {
    state.create_channel(input).await
}

#[tauri::command]
pub async fn move_channel(
    state: State<'_, AppState>,
    workspace_id: String,
    channel_id: String,
    new_parent_id: Option<String>,
) -> Result<Channel, String> {
    state
        .move_channel(&workspace_id, &channel_id, new_parent_id)
        .await
}

#[tauri::command]
pub async fn delete_channel(
    state: State<'_, AppState>,
    workspace_id: String,
    channel_id: String,
    strategy: ChannelDeleteStrategy,
) -> Result<(), String> {
    state
        .delete_channel(&workspace_id, &channel_id, strategy)
        .await
}

#[tauri::command]
pub async fn list_messages(
    state: State<'_, AppState>,
    workspace_id: String,
    channel_id: String,
    thread_root_id: Option<String>,
) -> Result<Vec<Message>, String> {
    state.list_messages(&workspace_id, &channel_id, thread_root_id.as_deref())
}

#[tauri::command]
pub async fn send_message(
    state: State<'_, AppState>,
    input: SendMessageInput,
) -> Result<Message, String> {
    state.send_message(input).await
}

#[tauri::command]
pub async fn edit_message(
    state: State<'_, AppState>,
    workspace_id: String,
    message_id: String,
    blocks: Vec<MessageBlock>,
) -> Result<Message, String> {
    state.edit_message(&workspace_id, &message_id, blocks).await
}

#[tauri::command]
pub async fn delete_message(
    state: State<'_, AppState>,
    workspace_id: String,
    message_id: String,
) -> Result<(), String> {
    state.delete_message(&workspace_id, &message_id).await
}

#[tauri::command]
pub async fn toggle_reaction(
    state: State<'_, AppState>,
    workspace_id: String,
    message_id: String,
    emoji: String,
) -> Result<Message, String> {
    state.toggle_reaction(&workspace_id, &message_id, &emoji).await
}

#[tauri::command]
pub async fn search_messages(
    state: State<'_, AppState>,
    workspace_id: String,
    query: String,
    channel_id: Option<String>,
) -> Result<Vec<SearchHit>, String> {
    state.search_messages(&workspace_id, &query, channel_id.as_deref())
}

#[tauri::command]
pub async fn upload_attachment(
    state: State<'_, AppState>,
    workspace_id: String,
    channel_id: String,
    filename: String,
    mime_type: String,
    bytes: Vec<u8>,
) -> Result<AttachmentRecord, String> {
    state
        .upload_attachment(&workspace_id, &channel_id, &filename, &mime_type, &bytes)
        .await
}

#[tauri::command]
pub async fn start_agent_run(
    state: State<'_, AppState>,
    input: StartAgentRunInput,
) -> Result<AgentRun, String> {
    state.start_agent_run(input).await
}

#[tauri::command]
pub async fn decide_approval(
    state: State<'_, AppState>,
    input: ApprovalDecisionInput,
) -> Result<Option<Message>, String> {
    state.decide_approval(input).await
}

#[tauri::command]
pub async fn get_ui_profile(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<UiProfile, String> {
    state.get_ui_profile(&workspace_id)
}

#[tauri::command]
pub async fn save_ui_profile(
    state: State<'_, AppState>,
    input: UpdateUiProfileInput,
) -> Result<UiProfile, String> {
    state.save_ui_profile(input).await
}
