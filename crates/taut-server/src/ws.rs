use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::IntoResponse;
use futures_util::{SinkExt, StreamExt};
use taut_protocol::{ClientWsMessage, ServerWsMessage};
use tokio::sync::broadcast;
use tracing::{debug, warn};

use crate::state::{AppState, WsBroadcast};
use crate::store::SessionContext;

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn send_server_msg(
    tx: &mut futures_util::stream::SplitSink<WebSocket, WsMessage>,
    msg: &ServerWsMessage,
) -> bool {
    match serde_json::to_string(msg) {
        Ok(text) => tx.send(WsMessage::Text(text.into())).await.is_ok(),
        Err(e) => {
            warn!("failed to serialize ws message: {e}");
            false
        }
    }
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut authed: Option<SessionContext> = None;
    let mut hub_rx: Option<broadcast::Receiver<WsBroadcast>> = None;

    loop {
        tokio::select! {
            incoming = ws_rx.next() => {
                let Some(frame_res) = incoming else {
                    break;
                };
                let frame = match frame_res {
                    Ok(f) => f,
                    Err(e) => {
                        debug!("ws receive error: {e}");
                        break;
                    }
                };
                match frame {
                    WsMessage::Text(text) => {
                        let parsed: Result<ClientWsMessage, _> = serde_json::from_str(&text);
                        let client_msg = match parsed {
                            Ok(m) => m,
                            Err(e) => {
                                let err = ServerWsMessage::Error {
                                    code: "bad_request".to_string(),
                                    message: format!("invalid message frame: {e}"),
                                };
                                if !send_server_msg(&mut ws_tx, &err).await {
                                    break;
                                }
                                continue;
                            }
                        };

                        match client_msg {
                            ClientWsMessage::Ping => {
                                if !send_server_msg(&mut ws_tx, &ServerWsMessage::Pong).await {
                                    break;
                                }
                            }
                            ClientWsMessage::Authenticate { token } => {
                                match state.store.get_session(&token).await {
                                    Ok(Some(session)) => {
                                        let rx = state.hub.subscribe(&session.workspace.id);
                                        let latest_seq = state
                                            .store
                                            .latest_seq(&session.workspace.id)
                                            .await
                                            .unwrap_or(0);
                                        let ack = ServerWsMessage::Authenticated {
                                            principal_id: session.principal.id.clone(),
                                            workspace_id: session.workspace.id.clone(),
                                            latest_seq,
                                        };
                                        authed = Some(session);
                                        hub_rx = Some(rx);
                                        if !send_server_msg(&mut ws_tx, &ack).await {
                                            break;
                                        }
                                    }
                                    Ok(None) => {
                                        let err = ServerWsMessage::Error {
                                            code: "unauthorized".to_string(),
                                            message: "invalid or expired token".to_string(),
                                        };
                                        if !send_server_msg(&mut ws_tx, &err).await {
                                            break;
                                        }
                                    }
                                    Err(e) => {
                                        let err = ServerWsMessage::Error {
                                            code: "internal_error".to_string(),
                                            message: e.to_string(),
                                        };
                                        if !send_server_msg(&mut ws_tx, &err).await {
                                            break;
                                        }
                                    }
                                }
                            }
                            ClientWsMessage::SyncFrom { after_seq } => {
                                let Some(ref session) = authed else {
                                    let err = ServerWsMessage::Error {
                                        code: "unauthorized".to_string(),
                                        message: "authenticate before syncing".to_string(),
                                    };
                                    if !send_server_msg(&mut ws_tx, &err).await {
                                        break;
                                    }
                                    continue;
                                };
                                match state
                                    .store
                                    .list_events_after(&session.workspace.id, after_seq, 1000)
                                    .await
                                {
                                    Ok(events) => {
                                        let mut failed = false;
                                        for envelope in events {
                                            if !send_server_msg(
                                                &mut ws_tx,
                                                &ServerWsMessage::Event { envelope },
                                            )
                                            .await
                                            {
                                                failed = true;
                                                break;
                                            }
                                        }
                                        if failed {
                                            break;
                                        }
                                    }
                                    Err(e) => {
                                        let err = ServerWsMessage::Error {
                                            code: "internal_error".to_string(),
                                            message: e.to_string(),
                                        };
                                        if !send_server_msg(&mut ws_tx, &err).await {
                                            break;
                                        }
                                    }
                                }
                            }
                            ClientWsMessage::Typing {
                                channel_id,
                                thread_root_id,
                            } => {
                                let Some(ref session) = authed else {
                                    let err = ServerWsMessage::Error {
                                        code: "unauthorized".to_string(),
                                        message: "authenticate before sending typing indicators"
                                            .to_string(),
                                    };
                                    if !send_server_msg(&mut ws_tx, &err).await {
                                        break;
                                    }
                                    continue;
                                };
                                state.hub.broadcast_typing(
                                    &session.workspace.id,
                                    channel_id,
                                    thread_root_id,
                                    session.principal.id.clone(),
                                );
                            }
                        }
                    }
                    WsMessage::Ping(payload) => {
                        if ws_tx.send(WsMessage::Pong(payload)).await.is_err() {
                            break;
                        }
                    }
                    WsMessage::Close(_) => break,
                    WsMessage::Binary(_) | WsMessage::Pong(_) => {}
                }
            }
            broadcast_msg = recv_hub(&mut hub_rx) => {
                match broadcast_msg {
                    Ok(WsBroadcast::Event(envelope)) => {
                        if !send_server_msg(
                            &mut ws_tx,
                            &ServerWsMessage::Event {
                                envelope: *envelope,
                            },
                        )
                        .await
                        {
                            break;
                        }
                    }
                    Ok(WsBroadcast::Typing {
                        channel_id,
                        thread_root_id,
                        principal_id,
                    }) => {
                        if !send_server_msg(
                            &mut ws_tx,
                            &ServerWsMessage::Typing {
                                channel_id,
                                thread_root_id,
                                principal_id,
                            },
                        )
                        .await
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        let err = ServerWsMessage::Error {
                            code: "lagged".to_string(),
                            message: format!("missed {skipped} live events; issue sync_from"),
                        };
                        if !send_server_msg(&mut ws_tx, &err).await {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

async fn recv_hub(
    rx: &mut Option<broadcast::Receiver<WsBroadcast>>,
) -> Result<WsBroadcast, broadcast::error::RecvError> {
    match rx {
        Some(receiver) => receiver.recv().await,
        None => std::future::pending().await,
    }
}
