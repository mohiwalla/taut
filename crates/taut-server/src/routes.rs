use axum::body::Bytes;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::header::{AUTHORIZATION, CONTENT_DISPOSITION, CONTENT_TYPE, ETAG};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use taut_protocol::*;

use crate::auth::{
    generate_magic_token, generate_session_token, hash_password, verify_password,
};
use crate::error::{ServerError, ServerResult};
use crate::state::{AppState, AuthSession};

pub async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "protocol_version": PROTOCOL_VERSION,
    }))
}

// ---------------------------------------------------------------------------
// Auth & OIDC
// ---------------------------------------------------------------------------

pub async fn list_auth_providers(State(state): State<AppState>) -> Json<Vec<AuthProviderInfo>> {
    Json(state.auth.list_providers())
}

pub async fn register(
    State(state): State<AppState>,
    Json(req): Json<RegisterRequest>,
) -> ServerResult<(StatusCode, Json<AuthResponse>)> {
    let pw_hash = hash_password(&req.password)?;
    let token = generate_session_token();
    let (auth, envelopes) = state
        .store
        .register_human(
            &req.email,
            &pw_hash,
            &req.display_name,
            req.handle.as_deref(),
            req.workspace_name.as_deref(),
            state.auth.public_url(),
            &token,
        )
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok((StatusCode::CREATED, Json(auth)))
}

pub async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> ServerResult<Json<AuthResponse>> {
    let account = state
        .store
        .find_human_by_email(&req.email)
        .await?
        .ok_or_else(|| ServerError::Unauthorized("invalid email or password".to_string()))?;

    let Some(ref hash) = account.password_hash else {
        return Err(ServerError::Unauthorized(
            "account uses passwordless or SSO login".to_string(),
        ));
    };

    if !verify_password(&req.password, hash)? {
        return Err(ServerError::Unauthorized(
            "invalid email or password".to_string(),
        ));
    }

    let token = generate_session_token();
    let auth = state
        .store
        .create_session(&account.principal_id, &account.workspace_id, &token)
        .await?;
    Ok(Json(auth))
}

pub async fn request_magic_link(
    State(state): State<AppState>,
    Json(req): Json<MagicLinkRequest>,
) -> ServerResult<Json<MagicLinkIssuedResponse>> {
    let token = generate_magic_token();
    let expires_at = Utc::now() + Duration::minutes(15);
    state
        .store
        .create_magic_link(&req.email, &token, expires_at)
        .await?;
    let dev_token = if state.auth.dev_auth_enabled() {
        Some(token)
    } else {
        None
    };
    Ok(Json(MagicLinkIssuedResponse {
        sent: true,
        dev_token,
    }))
}

pub async fn verify_magic_link(
    State(state): State<AppState>,
    Json(req): Json<MagicLinkVerifyRequest>,
) -> ServerResult<Json<AuthResponse>> {
    let email = state
        .store
        .consume_magic_link(&req.token)
        .await?
        .ok_or_else(|| {
            ServerError::Unauthorized("invalid, expired, or already used magic link".to_string())
        })?;
    let session_token = generate_session_token();
    let (auth, envelopes) = state
        .store
        .ensure_human_by_email(&email, state.auth.public_url(), &session_token)
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok(Json(auth))
}

pub async fn oidc_start(
    State(state): State<AppState>,
    Path(provider): Path<String>,
) -> ServerResult<Json<OidcStartResponse>> {
    let resp = state.auth.start_oidc(&provider)?;
    Ok(Json(resp))
}

#[derive(Debug, Deserialize)]
pub struct OidcCallbackQuery {
    pub code: String,
    pub state: String,
}

pub async fn oidc_callback(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    Query(query): Query<OidcCallbackQuery>,
) -> ServerResult<Json<AuthResponse>> {
    let user = state
        .auth
        .exchange_oidc_callback(&provider, &query.code, &query.state)
        .await?;
    let session_token = generate_session_token();
    let (auth, envelopes) = state
        .store
        .upsert_oidc_account(
            &user.provider,
            &user.subject,
            &user.email,
            &user.display_name,
            user.avatar_url.as_deref(),
            state.auth.public_url(),
            &session_token,
        )
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok(Json(auth))
}

// ---------------------------------------------------------------------------
// Channels (ltree nested channels)
// ---------------------------------------------------------------------------

pub async fn list_channels(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
) -> ServerResult<Json<Vec<Channel>>> {
    let channels = state.store.list_channels(&session.workspace.id).await?;
    Ok(Json(channels))
}

#[derive(Debug, Deserialize)]
pub struct CreateChannelBody {
    #[serde(default)]
    pub workspace_id: Option<WorkspaceId>,
    #[serde(default)]
    pub parent_id: Option<ChannelId>,
    pub name: String,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub is_private: bool,
    #[serde(default = "default_true")]
    pub inherit_parent_acl: bool,
    #[serde(default)]
    pub is_dm: bool,
}

fn default_true() -> bool {
    true
}

pub async fn create_channel(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Json(body): Json<CreateChannelBody>,
) -> ServerResult<(StatusCode, Json<Channel>)> {
    if body.name.trim().is_empty() {
        return Err(ServerError::BadRequest(
            "channel name cannot be empty".to_string(),
        ));
    }
    let req = CreateChannelRequest {
        workspace_id: body.workspace_id.unwrap_or_else(|| session.workspace.id.clone()),
        parent_id: body.parent_id,
        name: body.name,
        slug: body.slug,
        topic: body.topic,
        is_private: body.is_private,
        inherit_parent_acl: body.inherit_parent_acl,
        is_dm: body.is_dm,
    };
    let (channel, envelopes) = state
        .store
        .create_channel(&session.workspace.id, &session.principal.id, req)
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok((StatusCode::CREATED, Json(channel)))
}

pub async fn move_channel(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Path(channel_id): Path<String>,
    Json(req): Json<MoveChannelRequest>,
) -> ServerResult<Json<Channel>> {
    let (channel, envelopes) = state
        .store
        .move_channel(
            &session.workspace.id,
            &channel_id,
            req.new_parent_id.as_deref(),
        )
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok(Json(channel))
}

#[derive(Debug, Deserialize, Default)]
pub struct DeleteChannelQuery {
    pub strategy: Option<ChannelDeleteStrategy>,
}

#[derive(Debug, Serialize)]
pub struct DeleteChannelResponse {
    pub deleted_channel_id: ChannelId,
    pub strategy: ChannelDeleteStrategy,
    pub affected_channel_ids: Vec<ChannelId>,
}

pub async fn delete_channel(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Path(channel_id): Path<String>,
    Query(query): Query<DeleteChannelQuery>,
    body: Bytes,
) -> ServerResult<Json<DeleteChannelResponse>> {
    let strategy = if !body.is_empty() {
        let parsed: DeleteChannelRequest = serde_json::from_slice(&body)
            .map_err(|e| ServerError::BadRequest(format!("invalid delete channel body: {e}")))?;
        parsed.strategy
    } else {
        query
            .strategy
            .unwrap_or(ChannelDeleteStrategy::ReparentToParent)
    };

    let (affected, envelopes) = state
        .store
        .delete_channel(&session.workspace.id, &channel_id, strategy)
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok(Json(DeleteChannelResponse {
        deleted_channel_id: channel_id,
        strategy,
        affected_channel_ids: affected,
    }))
}

// ---------------------------------------------------------------------------
// Messages, Threads, Revisions & Reactions
// ---------------------------------------------------------------------------

pub async fn list_messages(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Path(channel_id): Path<String>,
    Query(query): Query<ListMessagesQuery>,
) -> ServerResult<Json<Vec<Message>>> {
    let messages = state
        .store
        .list_messages(&session.workspace.id, &channel_id, query)
        .await?;
    Ok(Json(messages))
}

#[derive(Debug, Deserialize)]
pub struct SendMessageBody {
    #[serde(default)]
    pub channel_id: Option<ChannelId>,
    #[serde(default)]
    pub thread_root_id: Option<MessageId>,
    #[serde(default)]
    pub client_nonce: Option<String>,
    pub blocks: Vec<MessageBlock>,
}

pub async fn send_message(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Path(channel_id): Path<String>,
    Json(body): Json<SendMessageBody>,
) -> ServerResult<(StatusCode, Json<Message>)> {
    let req = SendMessageRequest {
        channel_id: body.channel_id.unwrap_or(channel_id.clone()),
        thread_root_id: body.thread_root_id,
        client_nonce: body.client_nonce,
        blocks: body.blocks,
    };
    let req = SendMessageRequest {
        channel_id,
        ..req
    };
    let (message, envelopes) = state
        .store
        .send_message(&session.workspace.id, &session.principal.id, req)
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok((StatusCode::CREATED, Json(message)))
}

pub async fn edit_message(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Path(message_id): Path<String>,
    Json(req): Json<EditMessageRequest>,
) -> ServerResult<Json<Message>> {
    let (message, envelopes) = state
        .store
        .edit_message(
            &session.workspace.id,
            &session.principal.id,
            &message_id,
            req.blocks,
        )
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok(Json(message))
}

pub async fn list_message_revisions(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Path(message_id): Path<String>,
) -> ServerResult<Json<Vec<MessageRevision>>> {
    let revisions = state
        .store
        .list_message_revisions(&session.workspace.id, &message_id)
        .await?;
    Ok(Json(revisions))
}

#[derive(Debug, Serialize)]
pub struct DeleteMessageResponse {
    pub deleted: bool,
    pub message_id: MessageId,
    pub purged: bool,
}

pub async fn delete_message(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Path(message_id): Path<String>,
) -> ServerResult<Json<DeleteMessageResponse>> {
    let (purged, envelopes) = state
        .store
        .delete_message(&session.workspace.id, &session.principal.id, &message_id)
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok(Json(DeleteMessageResponse {
        deleted: true,
        message_id,
        purged,
    }))
}

pub async fn toggle_reaction(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Path(message_id): Path<String>,
    Json(req): Json<ToggleReactionRequest>,
) -> ServerResult<Json<Message>> {
    let (message, envelopes) = state
        .store
        .toggle_reaction(
            &session.workspace.id,
            &session.principal.id,
            &message_id,
            &req.emoji,
        )
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok(Json(message))
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

pub async fn search_messages(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Query(query): Query<SearchQuery>,
) -> ServerResult<Json<Vec<SearchHit>>> {
    let hits = state
        .store
        .search_messages(&session.workspace.id, query)
        .await?;
    Ok(Json(hits))
}

// ---------------------------------------------------------------------------
// Attachments (multipart upload + download)
// ---------------------------------------------------------------------------

pub async fn upload_attachment(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Path(channel_id): Path<String>,
    mut multipart: Multipart,
) -> ServerResult<(StatusCode, Json<AttachmentRecord>)> {
    if state
        .store
        .get_channel(&session.workspace.id, &channel_id)
        .await?
        .is_none()
    {
        return Err(ServerError::NotFound(format!(
            "channel '{channel_id}' not found"
        )));
    }

    let uploaded = if let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ServerError::BadRequest(format!("invalid multipart payload: {e}")))?
    {
        let filename = field
            .file_name()
            .map(ToString::to_string)
            .unwrap_or_else(|| "upload.bin".to_string());
        let mime_type = field
            .content_type()
            .map(ToString::to_string)
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let data = field
            .bytes()
            .await
            .map_err(|e| ServerError::BadRequest(format!("failed reading multipart bytes: {e}")))?;
        Some((filename, mime_type, data))
    } else {
        None
    };

    let (filename, mime_type, data) = uploaded
        .ok_or_else(|| ServerError::BadRequest("multipart form missing file field".to_string()))?;

    let attachment_id = new_id();
    let sha256 = hex::encode(Sha256::digest(&data));
    let size_bytes = data.len() as u64;
    let rel_dir = state.upload_dir.join(&session.workspace.id);
    tokio::fs::create_dir_all(&rel_dir).await?;
    let file_path = rel_dir.join(&attachment_id);
    tokio::fs::write(&file_path, &data).await?;

    let record = AttachmentRecord {
        id: attachment_id.clone(),
        workspace_id: session.workspace.id.clone(),
        channel_id,
        uploaded_by: session.principal.id.clone(),
        filename,
        mime_type,
        size_bytes,
        storage_key: format!("{}/{attachment_id}", session.workspace.id),
        sha256,
        url: format!("/api/v1/attachments/{attachment_id}"),
        created_at: Utc::now(),
    };

    let saved = state.store.create_attachment(record).await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

pub async fn download_attachment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(attachment_id): Path<String>,
) -> ServerResult<impl IntoResponse> {
    let record = state
        .store
        .get_attachment_by_id(&attachment_id)
        .await?
        .ok_or_else(|| ServerError::NotFound(format!("attachment '{attachment_id}' not found")))?;

    if let Some(auth_hdr) = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        let token = auth_hdr
            .strip_prefix("Bearer ")
            .or_else(|| auth_hdr.strip_prefix("bearer "))
            .map(str::trim)
            .unwrap_or("");
        let session = state
            .store
            .get_session(token)
            .await?
            .ok_or_else(|| ServerError::Unauthorized("invalid session token".to_string()))?;
        if session.workspace.id != record.workspace_id {
            return Err(ServerError::Forbidden(
                "attachment belongs to another workspace".to_string(),
            ));
        }
    }

    let path = state.upload_dir.join(&record.storage_key);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| ServerError::NotFound("attachment file missing on disk".to_string()))?;

    let mut resp_headers = HeaderMap::new();
    let content_type = HeaderValue::from_str(&record.mime_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    resp_headers.insert(CONTENT_TYPE, content_type);

    let safe_filename = record.filename.replace('"', "_");
    if let Ok(disp) = HeaderValue::from_str(&format!("inline; filename=\"{safe_filename}\"")) {
        resp_headers.insert(CONTENT_DISPOSITION, disp);
    }
    if let Ok(etag) = HeaderValue::from_str(&format!("\"{}\"", record.sha256)) {
        resp_headers.insert(ETAG, etag);
    }

    Ok((StatusCode::OK, resp_headers, bytes))
}

// ---------------------------------------------------------------------------
// Agents, Runs & Approvals
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct RegisterAgentBody {
    #[serde(default)]
    pub workspace_id: Option<WorkspaceId>,
    pub handle: String,
    pub display_name: String,
    pub execution_mode: AgentExecutionMode,
    pub harness: AgentHarnessKind,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub endpoint_url: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RegisterAgentResponse {
    pub principal: Principal,
    pub config: AgentConfig,
}

pub async fn register_agent(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Json(body): Json<RegisterAgentBody>,
) -> ServerResult<(StatusCode, Json<RegisterAgentResponse>)> {
    let req = RegisterAgentRequest {
        workspace_id: body.workspace_id.unwrap_or_else(|| session.workspace.id.clone()),
        handle: body.handle,
        display_name: body.display_name,
        execution_mode: body.execution_mode,
        harness: body.harness,
        model: body.model,
        capabilities: body.capabilities,
        endpoint_url: body.endpoint_url,
        command: body.command,
    };
    let ((principal, config), envelopes) = state
        .store
        .register_agent(&session.workspace.id, &session.principal.id, req)
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok((
        StatusCode::CREATED,
        Json(RegisterAgentResponse { principal, config }),
    ))
}

pub async fn start_agent_run(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Json(req): Json<StartAgentRunRequest>,
) -> ServerResult<(StatusCode, Json<AgentRun>)> {
    let (run, envelopes) = state
        .store
        .start_agent_run(&session.workspace.id, &session.principal.id, req)
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok((StatusCode::CREATED, Json(run)))
}

pub async fn decide_approval(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Json(req): Json<ApprovalDecisionRequest>,
) -> ServerResult<Json<Option<Message>>> {
    let (msg, envelopes) = state
        .store
        .decide_approval(&session.workspace.id, &session.principal.id, req)
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok(Json(msg))
}

// ---------------------------------------------------------------------------
// UI Profile
// ---------------------------------------------------------------------------

pub async fn get_ui_profile(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
) -> ServerResult<Json<UiProfile>> {
    let profile = state
        .store
        .get_ui_profile(&session.workspace.id, &session.principal.id)
        .await?;
    Ok(Json(profile))
}

pub async fn update_ui_profile(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Json(req): Json<UpdateUiProfileRequest>,
) -> ServerResult<Json<UiProfile>> {
    let (profile, envelopes) = state
        .store
        .update_ui_profile(&session.workspace.id, &session.principal.id, req)
        .await?;
    state.hub.broadcast_envelopes(&envelopes);
    Ok(Json(profile))
}

// ---------------------------------------------------------------------------
// Sync
// ---------------------------------------------------------------------------

pub async fn sync_pull(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Query(query): Query<SyncPullQuery>,
) -> ServerResult<Json<SyncPullResponse>> {
    let after_seq = query.after_seq.unwrap_or(0);
    let limit = query.limit.unwrap_or(500);
    let resp = state
        .store
        .sync_pull(&session.workspace.id, &session.principal.id, after_seq, limit)
        .await?;
    Ok(Json(resp))
}
