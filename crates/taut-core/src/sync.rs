use std::sync::Weak;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::multipart::{Form, Part};
use taut_protocol::{
    ApprovalDecisionRequest, AttachmentRecord, AuthResponse, Channel, ChannelDeleteStrategy,
    ClientWsMessage, CreateChannelRequest, DeleteChannelRequest, EditMessageRequest, LoginRequest,
    Message, MessageBlock, MoveChannelRequest, RegisterRequest, SendMessageRequest,
    ServerWsMessage, SyncPullResponse, ToggleReactionRequest, UiProfile, UpdateUiProfileRequest,
};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, warn};

use crate::core::{CoreInner, TautCore};
use crate::error::CoreError;
use crate::models::SessionRecord;

fn normalize_base_url(server_url: &str) -> String {
    server_url.trim_end_matches('/').to_string()
}

pub fn http_to_ws_url(server_url: &str) -> String {
    let base = normalize_base_url(server_url);
    if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}/ws")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}/ws")
    } else if base.starts_with("ws://") || base.starts_with("wss://") {
        format!("{base}/ws")
    } else {
        format!("ws://{base}/ws")
    }
}

async fn check_response(resp: reqwest::Response) -> Result<reqwest::Response, CoreError> {
    if resp.status().is_success() {
        return Ok(resp);
    }
    let status = resp.status().as_u16();
    let message = resp.text().await.unwrap_or_else(|_| "unknown error".into());
    Err(CoreError::Remote { status, message })
}

pub async fn authenticate(
    client: &reqwest::Client,
    server_url: &str,
    email: String,
    password: String,
    display_name: Option<String>,
    workspace_name: Option<String>,
    register: bool,
) -> Result<AuthResponse, CoreError> {
    let base = normalize_base_url(server_url);
    let resp = if register {
        let fallback_name = email.split('@').next().unwrap_or("User").to_string();
        let req = RegisterRequest {
            email,
            password,
            display_name: display_name.unwrap_or(fallback_name),
            handle: None,
            workspace_name,
        };
        client
            .post(format!("{base}/api/v1/auth/register"))
            .json(&req)
            .send()
            .await?
    } else {
        let req = LoginRequest { email, password };
        client
            .post(format!("{base}/api/v1/auth/login"))
            .json(&req)
            .send()
            .await?
    };

    let resp = check_response(resp).await?;
    Ok(resp.json::<AuthResponse>().await?)
}

pub async fn pull_sync(
    client: &reqwest::Client,
    server_url: &str,
    token: &str,
    after_seq: i64,
) -> Result<SyncPullResponse, CoreError> {
    let base = normalize_base_url(server_url);
    let resp = client
        .get(format!("{base}/api/v1/sync/pull?after_seq={after_seq}"))
        .bearer_auth(token)
        .send()
        .await?;
    let resp = check_response(resp).await?;
    Ok(resp.json::<SyncPullResponse>().await?)
}

pub async fn remote_create_channel(
    client: &reqwest::Client,
    session: &SessionRecord,
    req: &CreateChannelRequest,
) -> Result<Channel, CoreError> {
    let base = normalize_base_url(&session.server_url);
    let resp = client
        .post(format!("{base}/api/v1/channels"))
        .bearer_auth(&session.token)
        .json(req)
        .send()
        .await?;
    let resp = check_response(resp).await?;
    Ok(resp.json::<Channel>().await?)
}

pub async fn remote_move_channel(
    client: &reqwest::Client,
    session: &SessionRecord,
    channel_id: &str,
    new_parent_id: Option<String>,
) -> Result<Channel, CoreError> {
    let base = normalize_base_url(&session.server_url);
    let resp = client
        .post(format!("{base}/api/v1/channels/{channel_id}/move"))
        .bearer_auth(&session.token)
        .json(&MoveChannelRequest { new_parent_id })
        .send()
        .await?;
    let resp = check_response(resp).await?;
    Ok(resp.json::<Channel>().await?)
}

pub async fn remote_delete_channel(
    client: &reqwest::Client,
    session: &SessionRecord,
    channel_id: &str,
    strategy: ChannelDeleteStrategy,
) -> Result<(), CoreError> {
    let base = normalize_base_url(&session.server_url);
    let resp = client
        .delete(format!("{base}/api/v1/channels/{channel_id}"))
        .bearer_auth(&session.token)
        .json(&DeleteChannelRequest { strategy })
        .send()
        .await?;
    let _ = check_response(resp).await?;
    Ok(())
}

pub async fn remote_send_message(
    client: &reqwest::Client,
    session: &SessionRecord,
    req: &SendMessageRequest,
) -> Result<Message, CoreError> {
    let base = normalize_base_url(&session.server_url);
    let resp = client
        .post(format!("{base}/api/v1/channels/{}/messages", req.channel_id))
        .bearer_auth(&session.token)
        .json(req)
        .send()
        .await?;
    let resp = check_response(resp).await?;
    Ok(resp.json::<Message>().await?)
}

pub async fn remote_edit_message(
    client: &reqwest::Client,
    session: &SessionRecord,
    message_id: &str,
    blocks: Vec<MessageBlock>,
) -> Result<Message, CoreError> {
    let base = normalize_base_url(&session.server_url);
    let resp = client
        .patch(format!("{base}/api/v1/messages/{message_id}"))
        .bearer_auth(&session.token)
        .json(&EditMessageRequest { blocks })
        .send()
        .await?;
    let resp = check_response(resp).await?;
    Ok(resp.json::<Message>().await?)
}

pub async fn remote_delete_message(
    client: &reqwest::Client,
    session: &SessionRecord,
    message_id: &str,
) -> Result<(), CoreError> {
    let base = normalize_base_url(&session.server_url);
    let resp = client
        .delete(format!("{base}/api/v1/messages/{message_id}"))
        .bearer_auth(&session.token)
        .send()
        .await?;
    let _ = check_response(resp).await?;
    Ok(())
}

pub async fn remote_toggle_reaction(
    client: &reqwest::Client,
    session: &SessionRecord,
    message_id: &str,
    emoji: &str,
) -> Result<Message, CoreError> {
    let base = normalize_base_url(&session.server_url);
    let resp = client
        .post(format!("{base}/api/v1/messages/{message_id}/reactions"))
        .bearer_auth(&session.token)
        .json(&ToggleReactionRequest {
            emoji: emoji.to_string(),
        })
        .send()
        .await?;
    let resp = check_response(resp).await?;
    Ok(resp.json::<Message>().await?)
}

pub async fn remote_upload_attachment(
    client: &reqwest::Client,
    session: &SessionRecord,
    channel_id: &str,
    filename: &str,
    mime_type: &str,
    bytes: Vec<u8>,
) -> Result<AttachmentRecord, CoreError> {
    let base = normalize_base_url(&session.server_url);
    let part = Part::bytes(bytes)
        .file_name(filename.to_string())
        .mime_str(mime_type)
        .map_err(|e| CoreError::Validation(format!("invalid mime type {mime_type}: {e}")))?;
    let form = Form::new().part("file", part);
    let resp = client
        .post(format!("{base}/api/v1/channels/{channel_id}/attachments"))
        .bearer_auth(&session.token)
        .multipart(form)
        .send()
        .await?;
    let resp = check_response(resp).await?;
    Ok(resp.json::<AttachmentRecord>().await?)
}

pub async fn remote_save_ui_profile(
    client: &reqwest::Client,
    session: &SessionRecord,
    req: &UpdateUiProfileRequest,
) -> Result<UiProfile, CoreError> {
    let base = normalize_base_url(&session.server_url);
    let resp = client
        .put(format!("{base}/api/v1/ui-profile"))
        .bearer_auth(&session.token)
        .json(req)
        .send()
        .await?;
    let resp = check_response(resp).await?;
    Ok(resp.json::<UiProfile>().await?)
}

pub async fn remote_decide_approval(
    client: &reqwest::Client,
    session: &SessionRecord,
    req: &ApprovalDecisionRequest,
) -> Result<Option<Message>, CoreError> {
    let base = normalize_base_url(&session.server_url);
    let resp = client
        .post(format!("{base}/api/v1/agents/approvals"))
        .bearer_auth(&session.token)
        .json(req)
        .send()
        .await?;
    let resp = check_response(resp).await?;
    Ok(resp.json::<Option<Message>>().await?)
}

/// Spawns a background WebSocket catch-up sync task for a connected workspace.
/// Holds only a `Weak<CoreInner>` so dropping `TautCore` allows the task to exit cleanly.
pub(crate) fn spawn_ws_sync_task(
    weak_inner: Weak<CoreInner>,
    workspace_id: String,
    server_url: String,
    token: String,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let ws_url = http_to_ws_url(&server_url);
        let mut backoff = Duration::from_secs(1);

        loop {
            let Some(inner) = weak_inner.upgrade() else {
                break;
            };
            let core = TautCore::from_inner(inner);

            debug!(%workspace_id, %ws_url, "connecting websocket sync");
            match tokio_tungstenite::connect_async(&ws_url).await {
                Ok((ws_stream, _)) => {
                    backoff = Duration::from_secs(1);
                    let (mut write, mut read) = ws_stream.split();

                    let auth_frame = ClientWsMessage::Authenticate {
                        token: token.clone(),
                    };
                    if let Ok(payload) = serde_json::to_string(&auth_frame) {
                        if write.send(WsMessage::Text(payload.into())).await.is_err() {
                            tokio::time::sleep(backoff).await;
                            continue;
                        }
                    }

                    while let Some(frame) = read.next().await {
                        if weak_inner.strong_count() == 0 {
                            return;
                        }
                        let msg = match frame {
                            Ok(m) => m,
                            Err(err) => {
                                warn!(%workspace_id, error = %err, "websocket read error");
                                break;
                            }
                        };
                        match msg {
                            WsMessage::Text(text) => {
                                match serde_json::from_str::<ServerWsMessage>(&text) {
                                    Ok(ServerWsMessage::Authenticated { latest_seq, .. }) => {
                                        let cursor = core.get_sync_cursor(&workspace_id).unwrap_or(0);
                                        if latest_seq > cursor {
                                            let catchup =
                                                ClientWsMessage::SyncFrom { after_seq: cursor };
                                            if let Ok(p) = serde_json::to_string(&catchup) {
                                                let _ = write.send(WsMessage::Text(p.into())).await;
                                            }
                                        }
                                    }
                                    Ok(ServerWsMessage::Event { envelope }) => {
                                        if let Err(err) = core.apply_sync_envelope(envelope) {
                                            warn!(%workspace_id, error = %err, "failed to apply ws sync envelope");
                                        }
                                    }
                                    Ok(ServerWsMessage::Error { code, message }) => {
                                        warn!(%workspace_id, %code, %message, "server ws error");
                                    }
                                    Ok(ServerWsMessage::Pong)
                                    | Ok(ServerWsMessage::Typing { .. }) => {}
                                    Err(err) => {
                                        debug!(%workspace_id, error = %err, "ignoring unrecognized ws frame");
                                    }
                                }
                            }
                            WsMessage::Ping(data) => {
                                let _ = write.send(WsMessage::Pong(data)).await;
                            }
                            WsMessage::Close(_) => break,
                            _ => {}
                        }
                    }
                }
                Err(err) => {
                    debug!(%workspace_id, error = %err, "websocket connect failed; will retry");
                }
            }

            drop(core);
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    })
}
