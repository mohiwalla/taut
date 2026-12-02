use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use taut_protocol::{ChannelId, MessageId, PrincipalId, SyncEnvelope, WorkspaceId};
use tokio::sync::broadcast;

use crate::auth::AuthService;
use crate::error::ServerError;
use crate::store::{SessionContext, Store};

#[derive(Debug, Clone)]
pub enum WsBroadcast {
    Event(Box<SyncEnvelope>),
    Typing {
        channel_id: ChannelId,
        thread_root_id: Option<MessageId>,
        principal_id: PrincipalId,
    },
}

#[derive(Default)]
pub struct WorkspaceHub {
    channels: RwLock<HashMap<WorkspaceId, broadcast::Sender<WsBroadcast>>>,
}

impl WorkspaceHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn subscribe(&self, workspace_id: &str) -> broadcast::Receiver<WsBroadcast> {
        let mut guard = self.channels.write().expect("workspace hub lock");
        let tx = guard
            .entry(workspace_id.to_string())
            .or_insert_with(|| broadcast::channel(512).0);
        tx.subscribe()
    }

    pub fn broadcast_envelopes(&self, envelopes: &[SyncEnvelope]) {
        if envelopes.is_empty() {
            return;
        }
        let guard = self.channels.read().expect("workspace hub lock");
        for env in envelopes {
            if let Some(tx) = guard.get(&env.workspace_id) {
                let _ = tx.send(WsBroadcast::Event(Box::new(env.clone())));
            }
        }
    }

    pub fn broadcast_typing(
        &self,
        workspace_id: &str,
        channel_id: ChannelId,
        thread_root_id: Option<MessageId>,
        principal_id: PrincipalId,
    ) {
        let guard = self.channels.read().expect("workspace hub lock");
        if let Some(tx) = guard.get(workspace_id) {
            let _ = tx.send(WsBroadcast::Typing {
                channel_id,
                thread_root_id,
                principal_id,
            });
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<dyn Store>,
    pub auth: Arc<AuthService>,
    pub hub: Arc<WorkspaceHub>,
    pub upload_dir: PathBuf,
}

impl AppState {
    pub fn new(store: Arc<dyn Store>, auth: Arc<AuthService>, upload_dir: PathBuf) -> Self {
        Self {
            store,
            auth,
            hub: Arc::new(WorkspaceHub::new()),
            upload_dir,
        }
    }
}

pub struct AuthSession(pub SessionContext);

impl FromRequestParts<AppState> for AuthSession {
    type Rejection = ServerError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                ServerError::Unauthorized("missing Authorization header".to_string())
            })?;

        let token = header
            .strip_prefix("Bearer ")
            .or_else(|| header.strip_prefix("bearer "))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| {
                ServerError::Unauthorized("invalid Authorization bearer token".to_string())
            })?;

        let session = state
            .store
            .get_session(token)
            .await?
            .ok_or_else(|| ServerError::Unauthorized("invalid or expired session".to_string()))?;

        Ok(AuthSession(session))
    }
}
