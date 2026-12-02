use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::Form;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use taut_protocol::*;
use taut_server::auth::{AuthConfig, AuthService, OidcProviderConfig};
use taut_server::build_router;
use taut_server::state::AppState;
use taut_server::store::memory::MemoryStore;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as TungMessage;

struct TestServer {
    base_url: String,
    ws_url: String,
    _upload_dir: TempDir,
}

async fn spawn_mock_oidc_provider() -> String {
    #[derive(serde::Deserialize)]
    struct TokenForm {
        grant_type: String,
        code: String,
        code_verifier: String,
    }

    let app = Router::new()
        .route(
            "/token",
            post(|Form(form): Form<TokenForm>| async move {
                assert_eq!(form.grant_type, "authorization_code");
                assert_eq!(form.code, "mock_auth_code_123");
                assert!(!form.code_verifier.is_empty());
                Json(json!({
                    "access_token": "mock_access_token_xyz",
                    "token_type": "Bearer"
                }))
            }),
        )
        .route(
            "/userinfo",
            get(|| async {
                Json(json!({
                    "sub": "oidc-user-42",
                    "email": "ada@taut.test",
                    "name": "Ada Lovelace",
                    "picture": "https://example.test/ada.png"
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

async fn spawn_test_server(mock_oidc_base: Option<&str>) -> TestServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let ws_url = format!("ws://{addr}/ws");
    let upload_dir = TempDir::new().unwrap();

    let mut auth_cfg = AuthConfig::from_env(base_url.clone(), true)
        .with_google("google-client-id-123", "google-client-secret-456")
        .with_microsoft(
            "ms-client-id-789",
            "ms-client-secret-abc",
            Some("organizations"),
        );

    if let Some(oidc_base) = mock_oidc_base {
        auth_cfg = auth_cfg.with_custom_oidc(OidcProviderConfig {
            id: "oidc".to_string(),
            label: "OIDC".to_string(),
            client_id: "custom-cid".to_string(),
            client_secret: "custom-secret".to_string(),
            authorize_url: format!("{oidc_base}/authorize"),
            token_url: format!("{oidc_base}/token"),
            userinfo_url: format!("{oidc_base}/userinfo"),
            scope: "openid email profile".to_string(),
            configured: true,
        });
    }

    let store = Arc::new(MemoryStore::new());
    let auth = Arc::new(AuthService::new(auth_cfg));
    let state = AppState::new(store, auth, upload_dir.path().to_path_buf());
    let app = build_router(state);

    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    TestServer {
        base_url,
        ws_url,
        _upload_dir: upload_dir,
    }
}

#[tokio::test]
async fn full_server_e2e_flow() {
    let mock_oidc = spawn_mock_oidc_provider().await;
    let srv = spawn_test_server(Some(&mock_oidc)).await;
    let client = reqwest::Client::new();

    // 1. Health endpoint
    let health: Value = client
        .get(format!("{}/health", srv.base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(health["status"], "ok");

    // 2. Auth: register + login + invalid password rejection
    let reg_res = client
        .post(format!("{}/api/v1/auth/register", srv.base_url))
        .json(&RegisterRequest {
            email: "alice@taut.test".to_string(),
            password: "super-secret-password".to_string(),
            display_name: "Alice".to_string(),
            handle: Some("alice".to_string()),
            workspace_name: Some("Acme Rust".to_string()),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(reg_res.status(), 201);
    let auth: AuthResponse = reg_res.json().await.unwrap();
    assert!(auth.token.starts_with("taut_"));
    assert_eq!(auth.principal.handle, "alice");
    assert_eq!(auth.workspace.name, "Acme Rust");

    let bad_login = client
        .post(format!("{}/api/v1/auth/login", srv.base_url))
        .json(&LoginRequest {
            email: "alice@taut.test".to_string(),
            password: "wrong-password".to_string(),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(bad_login.status(), 401);

    let login_res: AuthResponse = client
        .post(format!("{}/api/v1/auth/login", srv.base_url))
        .json(&LoginRequest {
            email: "alice@taut.test".to_string(),
            password: "super-secret-password".to_string(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = login_res.token.clone();
    let ws_id = login_res.workspace.id.clone();

    // 3. Magic link flow (returns dev_token in dev-memory mode, one-time use)
    let ml_issue: MagicLinkIssuedResponse = client
        .post(format!("{}/api/v1/auth/magic-link", srv.base_url))
        .json(&MagicLinkRequest {
            email: "bob@taut.test".to_string(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(ml_issue.sent);
    let dev_token = ml_issue.dev_token.expect("dev_token should be present");

    let ml_verify: AuthResponse = client
        .post(format!("{}/api/v1/auth/magic-link/verify", srv.base_url))
        .json(&MagicLinkVerifyRequest {
            token: dev_token.clone(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ml_verify.workspace.id, ws_id);

    // Reusing the same magic link must fail
    let ml_reuse = client
        .post(format!("{}/api/v1/auth/magic-link/verify", srv.base_url))
        .json(&MagicLinkVerifyRequest { token: dev_token })
        .send()
        .await
        .unwrap();
    assert_eq!(ml_reuse.status(), 401);

    // 4. Auth providers + Google & Microsoft OIDC PKCE start URLs + mock OIDC callback
    let providers: Vec<AuthProviderInfo> = client
        .get(format!("{}/api/v1/auth/providers", srv.base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let find_provider = |id: &str| providers.iter().find(|p| p.id == id).unwrap();
    assert!(find_provider("email_password").configured);
    assert!(find_provider("magic_link").configured);
    assert!(find_provider("google").configured);
    assert!(find_provider("microsoft").configured);
    assert!(!find_provider("workos").configured);
    assert!(find_provider("oidc").configured);

    let google_start: OidcStartResponse = client
        .get(format!("{}/api/v1/auth/oidc/google/start", srv.base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(google_start.provider, "google");
    assert!(google_start
        .authorize_url
        .starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
    assert!(google_start
        .authorize_url
        .contains("code_challenge_method=S256"));
    assert!(google_start
        .authorize_url
        .contains("client_id=google-client-id-123"));

    let ms_start: OidcStartResponse = client
        .get(format!("{}/api/v1/auth/oidc/microsoft/start", srv.base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ms_start.provider, "microsoft");
    assert!(ms_start
        .authorize_url
        .starts_with("https://login.microsoftonline.com/organizations/oauth2/v2.0/authorize?"));
    assert!(ms_start
        .authorize_url
        .contains("code_challenge_method=S256"));

    // End-to-end OIDC callback against mock token + userinfo provider
    let custom_start: OidcStartResponse = client
        .get(format!("{}/api/v1/auth/oidc/oidc/start", srv.base_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let oidc_auth: AuthResponse = client
        .get(format!(
            "{}/api/v1/auth/oidc/oidc/callback?code=mock_auth_code_123&state={}",
            srv.base_url, custom_start.state
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(oidc_auth.principal.display_name, "Ada Lovelace");
    assert_eq!(
        oidc_auth.principal.avatar_url.as_deref(),
        Some("https://example.test/ada.png")
    );

    // 5. Nested channels: create, move, cycle-check, reparent delete, cascade delete
    let eng: Channel = client
        .post(format!("{}/api/v1/channels", srv.base_url))
        .bearer_auth(&token)
        .json(&CreateChannelRequest {
            workspace_id: ws_id.clone(),
            parent_id: None,
            name: "Engineering".to_string(),
            slug: None,
            topic: Some("Core eng".to_string()),
            is_private: false,
            inherit_parent_acl: true,
            is_dm: false,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(eng.path, "engineering");

    let backend: Channel = client
        .post(format!("{}/api/v1/channels", srv.base_url))
        .bearer_auth(&token)
        .json(&CreateChannelRequest {
            workspace_id: ws_id.clone(),
            parent_id: Some(eng.id.clone()),
            name: "Backend".to_string(),
            slug: None,
            topic: None,
            is_private: false,
            inherit_parent_acl: true,
            is_dm: false,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(backend.path, "engineering.backend");

    let sync_ch: Channel = client
        .post(format!("{}/api/v1/channels", srv.base_url))
        .bearer_auth(&token)
        .json(&CreateChannelRequest {
            workspace_id: ws_id.clone(),
            parent_id: Some(backend.id.clone()),
            name: "Sync".to_string(),
            slug: None,
            topic: None,
            is_private: false,
            inherit_parent_acl: true,
            is_dm: false,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sync_ch.path, "engineering.backend.sync");

    let product: Channel = client
        .post(format!("{}/api/v1/channels", srv.base_url))
        .bearer_auth(&token)
        .json(&CreateChannelRequest {
            workspace_id: ws_id.clone(),
            parent_id: None,
            name: "Product".to_string(),
            slug: None,
            topic: None,
            is_private: false,
            inherit_parent_acl: true,
            is_dm: false,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    // Move `backend` under `product` -> updates `backend` AND `sync`
    let moved_backend: Channel = client
        .post(format!(
            "{}/api/v1/channels/{}/move",
            srv.base_url, backend.id
        ))
        .bearer_auth(&token)
        .json(&MoveChannelRequest {
            new_parent_id: Some(product.id.clone()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(moved_backend.path, "product.backend");

    // Cycle check: moving `product` under `sync` must fail with 400
    let cycle_res = client
        .post(format!(
            "{}/api/v1/channels/{}/move",
            srv.base_url, product.id
        ))
        .bearer_auth(&token)
        .json(&MoveChannelRequest {
            new_parent_id: Some(sync_ch.id.clone()),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(cycle_res.status(), 400);

    let all_channels: Vec<Channel> = client
        .get(format!("{}/api/v1/channels", srv.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let sync_after_move = all_channels.iter().find(|c| c.id == sync_ch.id).unwrap();
    assert_eq!(sync_after_move.path, "product.backend.sync");

    // Reparent delete `backend` -> `sync` becomes direct child of `product` (`product.sync`)
    let reparent_del = client
        .delete(format!("{}/api/v1/channels/{}", srv.base_url, backend.id))
        .bearer_auth(&token)
        .json(&DeleteChannelRequest {
            strategy: ChannelDeleteStrategy::ReparentToParent,
        })
        .send()
        .await
        .unwrap();
    assert!(reparent_del.status().is_success());

    let after_reparent: Vec<Channel> = client
        .get(format!("{}/api/v1/channels", srv.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!after_reparent.iter().any(|c| c.id == backend.id));
    let sync_reparented = after_reparent.iter().find(|c| c.id == sync_ch.id).unwrap();
    assert_eq!(sync_reparented.parent_id.as_deref(), Some(product.id.as_str()));
    assert_eq!(sync_reparented.path, "product.sync");

    // Cascade delete `product` -> removes both `product` and `sync`
    let cascade_del = client
        .delete(format!("{}/api/v1/channels/{}", srv.base_url, product.id))
        .bearer_auth(&token)
        .json(&DeleteChannelRequest {
            strategy: ChannelDeleteStrategy::Cascade,
        })
        .send()
        .await
        .unwrap();
    assert!(cascade_del.status().is_success());

    let after_cascade: Vec<Channel> = client
        .get(format!("{}/api/v1/channels", srv.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!after_cascade.iter().any(|c| c.id == product.id));
    assert!(!after_cascade.iter().any(|c| c.id == sync_ch.id));

    // 6. Messages: send, thread reply, unlimited edits + revisions, reactions, search, hard delete
    let msg1: Message = client
        .post(format!(
            "{}/api/v1/channels/{}/messages",
            srv.base_url, eng.id
        ))
        .bearer_auth(&token)
        .json(&SendMessageRequest {
            channel_id: eng.id.clone(),
            thread_root_id: None,
            client_nonce: Some("nonce-1".to_string()),
            blocks: vec![MessageBlock::Markdown {
                text: "Initial FTS5 benchmark report".to_string(),
            }],
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let reply: Message = client
        .post(format!(
            "{}/api/v1/channels/{}/messages",
            srv.base_url, eng.id
        ))
        .bearer_auth(&token)
        .json(&SendMessageRequest {
            channel_id: eng.id.clone(),
            thread_root_id: Some(msg1.id.clone()),
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Thread reply confirming 4ms p99".to_string(),
            }],
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(reply.thread_root_id.as_deref(), Some(msg1.id.as_str()));

    // Unlimited edits (twice)
    let edited1: Message = client
        .patch(format!("{}/api/v1/messages/{}", srv.base_url, msg1.id))
        .bearer_auth(&token)
        .json(&EditMessageRequest {
            blocks: vec![MessageBlock::Markdown {
                text: "Updated FTS5 benchmark report v2".to_string(),
            }],
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(edited1.edited_at.is_some());

    let edited2: Message = client
        .patch(format!("{}/api/v1/messages/{}", srv.base_url, msg1.id))
        .bearer_auth(&token)
        .json(&EditMessageRequest {
            blocks: vec![MessageBlock::Markdown {
                text: "Final FTS5 quantum benchmark report v3".to_string(),
            }],
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(edited2.reply_count, 1);

    let revisions: Vec<MessageRevision> = client
        .get(format!(
            "{}/api/v1/messages/{}/revisions",
            srv.base_url, msg1.id
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(revisions.len(), 2);

    // Reactions toggle on & off
    let rx_on: Message = client
        .post(format!(
            "{}/api/v1/messages/{}/reactions",
            srv.base_url, msg1.id
        ))
        .bearer_auth(&token)
        .json(&ToggleReactionRequest {
            emoji: "🚀".to_string(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rx_on.reactions.len(), 1);
    assert_eq!(rx_on.reactions[0].count, 1);

    let rx_off: Message = client
        .post(format!(
            "{}/api/v1/messages/{}/reactions",
            srv.base_url, msg1.id
        ))
        .bearer_auth(&token)
        .json(&ToggleReactionRequest {
            emoji: "🚀".to_string(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(rx_off.reactions.is_empty());

    // Search
    let hits: Vec<SearchHit> = client
        .get(format!(
            "{}/api/v1/search?q=quantum&channel_id={}",
            srv.base_url, eng.id
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].message.id, msg1.id);

    // Hard delete reply
    let del_resp: Value = client
        .delete(format!("{}/api/v1/messages/{}", srv.base_url, reply.id))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(del_resp["purged"], true);

    let remaining_replies: Vec<Message> = client
        .get(format!(
            "{}/api/v1/channels/{}/messages?thread_root_id={}",
            srv.base_url, eng.id, msg1.id
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(remaining_replies.is_empty());

    // 7. Multipart attachment upload + download
    let payload_bytes = b"hello taut attachment binary payload\n".to_vec();
    let expected_sha = hex::encode(Sha256::digest(&payload_bytes));
    let part = reqwest::multipart::Part::bytes(payload_bytes.clone())
        .file_name("report.txt")
        .mime_str("text/plain")
        .unwrap();
    let form = reqwest::multipart::Form::new().part("file", part);

    let att: AttachmentRecord = client
        .post(format!(
            "{}/api/v1/channels/{}/attachments",
            srv.base_url, eng.id
        ))
        .bearer_auth(&token)
        .multipart(form)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(att.filename, "report.txt");
    assert_eq!(att.sha256, expected_sha);
    assert_eq!(att.size_bytes, payload_bytes.len() as u64);

    let dl_res = client
        .get(format!("{}{}", srv.base_url, att.url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(dl_res.status(), 200);
    assert_eq!(dl_res.bytes().await.unwrap().as_ref(), payload_bytes.as_slice());

    // 8. Real WebSocket: Authenticate + Ping/Pong + live fanout + SyncFrom catch-up
    let (mut ws, _) = tokio_tungstenite::connect_async(&srv.ws_url)
        .await
        .expect("ws connect");

    ws.send(TungMessage::Text(
        serde_json::to_string(&ClientWsMessage::Ping).unwrap().into(),
    ))
    .await
    .unwrap();
    let pong_frame = ws.next().await.unwrap().unwrap();
    let pong: ServerWsMessage = serde_json::from_str(pong_frame.to_text().unwrap()).unwrap();
    assert!(matches!(pong, ServerWsMessage::Pong));

    ws.send(TungMessage::Text(
        serde_json::to_string(&ClientWsMessage::Authenticate {
            token: token.clone(),
        })
        .unwrap()
        .into(),
    ))
    .await
    .unwrap();
    let auth_frame = ws.next().await.unwrap().unwrap();
    let auth_ack: ServerWsMessage = serde_json::from_str(auth_frame.to_text().unwrap()).unwrap();
    let initial_seq = match auth_ack {
        ServerWsMessage::Authenticated { latest_seq, .. } => latest_seq,
        other => panic!("expected Authenticated, got {other:?}"),
    };

    // Send a REST message and verify live WS fanout
    let live_msg: Message = client
        .post(format!(
            "{}/api/v1/channels/{}/messages",
            srv.base_url, eng.id
        ))
        .bearer_auth(&token)
        .json(&SendMessageRequest {
            channel_id: eng.id.clone(),
            thread_root_id: None,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Live WS broadcast test".to_string(),
            }],
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let live_frame = tokio::time::timeout(Duration::from_secs(3), ws.next())
        .await
        .expect("timed out waiting for ws live event")
        .unwrap()
        .unwrap();
    let live_evt: ServerWsMessage = serde_json::from_str(live_frame.to_text().unwrap()).unwrap();
    let after_live_seq = match live_evt {
        ServerWsMessage::Event { envelope } => {
            assert!(envelope.seq > initial_seq);
            match envelope.event {
                SyncEvent::MessageCreated { message } => assert_eq!(message.id, live_msg.id),
                other => panic!("unexpected sync event: {other:?}"),
            }
            envelope.seq
        }
        other => panic!("expected Event frame, got {other:?}"),
    };

    // Close WS, send a message while offline, reconnect and catch up via SyncFrom
    ws.close(None).await.unwrap();

    let missed_msg: Message = client
        .post(format!(
            "{}/api/v1/channels/{}/messages",
            srv.base_url, eng.id
        ))
        .bearer_auth(&token)
        .json(&SendMessageRequest {
            channel_id: eng.id.clone(),
            thread_root_id: None,
            client_nonce: None,
            blocks: vec![MessageBlock::Markdown {
                text: "Missed while disconnected".to_string(),
            }],
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let (mut ws2, _) = tokio_tungstenite::connect_async(&srv.ws_url)
        .await
        .expect("ws reconnect");
    ws2.send(TungMessage::Text(
        serde_json::to_string(&ClientWsMessage::Authenticate {
            token: token.clone(),
        })
        .unwrap()
        .into(),
    ))
    .await
    .unwrap();
    let _ = ws2.next().await.unwrap().unwrap();

    ws2.send(TungMessage::Text(
        serde_json::to_string(&ClientWsMessage::SyncFrom {
            after_seq: after_live_seq,
        })
        .unwrap()
        .into(),
    ))
    .await
    .unwrap();

    let catchup_frame = tokio::time::timeout(Duration::from_secs(3), ws2.next())
        .await
        .expect("timed out waiting for SyncFrom catch-up")
        .unwrap()
        .unwrap();
    let catchup_evt: ServerWsMessage =
        serde_json::from_str(catchup_frame.to_text().unwrap()).unwrap();
    match catchup_evt {
        ServerWsMessage::Event { envelope } => match envelope.event {
            SyncEvent::MessageCreated { message } => assert_eq!(message.id, missed_msg.id),
            other => panic!("unexpected catchup event: {other:?}"),
        },
        other => panic!("expected catchup Event, got {other:?}"),
    }
    ws2.close(None).await.unwrap();

    // 9. Agents, Runs, Approvals & UI Profile + Workspace MCP Server (/mcp)
    let reg_agent: Value = client
        .post(format!("{}/api/v1/agents", srv.base_url))
        .bearer_auth(&token)
        .json(&RegisterAgentRequest {
            workspace_id: ws_id.clone(),
            handle: "codex".to_string(),
            display_name: "Codex Agent".to_string(),
            execution_mode: AgentExecutionMode::LocalPaired,
            harness: AgentHarnessKind::Codex,
            model: Some("gpt-5.3-codex".to_string()),
            capabilities: vec!["mcp".to_string(), "code_diff".to_string()],
            endpoint_url: None,
            command: Some("codex".to_string()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let agent_id = reg_agent["principal"]["id"].as_str().unwrap().to_string();

    let run: AgentRun = client
        .post(format!("{}/api/v1/agents/runs", srv.base_url))
        .bearer_auth(&token)
        .json(&StartAgentRunRequest {
            agent_id,
            channel_id: eng.id.clone(),
            thread_root_id: None,
            prompt: "Audit ltree queries".to_string(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(run.status, AgentRunStatus::Running);

    // MCP initialize + tools/list
    let mcp_init: Value = client
        .post(format!("{}/mcp", srv.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {}
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mcp_init["result"]["serverInfo"]["name"], "taut-workspace-mcp");

    let mcp_list: Value = client
        .post(format!("{}/mcp", srv.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tool_names: Vec<&str> = mcp_list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "list_channels",
        "read_messages",
        "post_message",
        "reply_thread",
        "search_messages",
        "post_approval_card",
        "update_ui_profile",
    ] {
        assert!(tool_names.contains(&expected), "missing MCP tool {expected}");
    }

    // MCP tools/call: post_approval_card
    let mcp_card: Value = client
        .post(format!("{}/mcp", srv.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "post_approval_card",
                "arguments": {
                    "channel_id": eng.id,
                    "run_id": run.id,
                    "approval_id": "appr_e2e_1",
                    "title": "Run cargo test",
                    "description": "Execute test suite for taut-server",
                    "action_kind": "shell_exec",
                    "scope": "crates/taut-server"
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mcp_card["result"]["isError"], false);

    // Approve card via REST endpoint
    let approved_msg: Option<Message> = client
        .post(format!("{}/api/v1/agents/approvals", srv.base_url))
        .bearer_auth(&token)
        .json(&ApprovalDecisionRequest {
            run_id: run.id.clone(),
            approval_id: "appr_e2e_1".to_string(),
            approved: true,
            comment: Some("Looks good".to_string()),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let approved_msg = approved_msg.expect("approval message should be updated");
    match &approved_msg.blocks[0] {
        MessageBlock::ApprovalCard { status, .. } => assert_eq!(*status, ApprovalStatus::Approved),
        other => panic!("expected ApprovalCard, got {other:?}"),
    }

    // MCP tools/call: update_ui_profile + verify via GET /api/v1/ui-profile
    let mut tokens = BTreeMap::new();
    tokens.insert("--taut-accent".to_string(), "#22c55e".to_string());
    let mcp_profile: Value = client
        .post(format!("{}/mcp", srv.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "update_ui_profile",
                "arguments": {
                    "theme_name": "taut-forest",
                    "theme_tokens": tokens,
                    "sidebar_width": 288
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mcp_profile["result"]["isError"], false);

    let profile: UiProfile = client
        .get(format!("{}/api/v1/ui-profile", srv.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(profile.theme_name, "taut-forest");
    assert_eq!(profile.sidebar_width, 288);
    assert_eq!(
        profile.theme_tokens.get("--taut-accent").map(String::as_str),
        Some("#22c55e")
    );

    // Sync pull snapshot check
    let pull: SyncPullResponse = client
        .get(format!("{}/api/v1/sync/pull?after_seq=0", srv.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(pull.latest_seq > 0);
    assert!(!pull.events.is_empty());
    assert_eq!(pull.workspaces.len(), 1);
    assert!(!pull.channels.is_empty());
    assert_eq!(pull.agent_configs.len(), 1);
}

#[tokio::test]
async fn demo_seed_compliance_policies_typing_and_mcp_tools() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let ws_url = format!("ws://{addr}/ws");
    let upload_dir = TempDir::new().unwrap();

    let store = Arc::new(MemoryStore::with_demo_seed(&base_url));
    let auth_cfg = AuthConfig::from_env(base_url.clone(), true);
    let state = AppState::new(
        store.clone(),
        Arc::new(AuthService::new(auth_cfg)),
        upload_dir.path().to_path_buf(),
    );
    let app = build_router(state);
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::new();

    // Login with seeded demo user
    let login: AuthResponse = client
        .post(format!("{base_url}/api/v1/auth/login"))
        .json(&LoginRequest {
            email: "demo@taut.local".to_string(),
            password: "taut-demo-123".to_string(),
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = login.token;

    // MCP list_channels, post_message, reply_thread, read_messages, search_messages
    let list_ch: Value = client
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": { "name": "list_channels", "arguments": {} }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let channels = list_ch["result"]["structuredContent"]["channels"]
        .as_array()
        .unwrap();
    assert!(channels
        .iter()
        .any(|c| c["path"] == "engineering.backend.sync"));

    let posted: Value = client
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "post_message",
                "arguments": {
                    "channel_id": "ch_general",
                    "text": "MCP nebula diagnostic message"
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let root_id = posted["result"]["structuredContent"]["message"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let replied: Value = client
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "reply_thread",
                "arguments": {
                    "channel_id": "ch_general",
                    "thread_root_id": root_id,
                    "text": "MCP thread reply"
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(replied["result"]["isError"], false);

    let read_res: Value = client
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "name": "read_messages",
                "arguments": {
                    "channel_id": "ch_general",
                    "thread_root_id": root_id
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        read_res["result"]["structuredContent"]["messages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let search_res: Value = client
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "tools/call",
            "params": {
                "name": "search_messages",
                "arguments": { "query": "nebula" }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        search_res["result"]["structuredContent"]["hits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Toggle compliance_mode=true and edit_history_visible=false
    store
        .set_workspace_policies(&login.workspace.id, false, true)
        .unwrap();

    let _: Message = client
        .patch(format!("{base_url}/api/v1/messages/{root_id}"))
        .bearer_auth(&token)
        .json(&EditMessageRequest {
            blocks: vec![MessageBlock::Markdown {
                text: "Edited with revision history disabled".to_string(),
            }],
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let revs: Vec<MessageRevision> = client
        .get(format!("{base_url}/api/v1/messages/{root_id}/revisions"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(revs.is_empty());

    let soft_del: Value = client
        .delete(format!("{base_url}/api/v1/messages/{root_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(soft_del["purged"], false);

    // WS typing broadcast between two connections
    let (mut ws_a, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
    let (mut ws_b, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
    for ws in [&mut ws_a, &mut ws_b] {
        ws.send(TungMessage::Text(
            serde_json::to_string(&ClientWsMessage::Authenticate {
                token: token.clone(),
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();
        let _ = ws.next().await.unwrap().unwrap();
    }

    ws_a.send(TungMessage::Text(
        serde_json::to_string(&ClientWsMessage::Typing {
            channel_id: "ch_general".to_string(),
            thread_root_id: None,
        })
        .unwrap()
        .into(),
    ))
    .await
    .unwrap();

    let typing_frame = tokio::time::timeout(Duration::from_secs(3), ws_b.next())
        .await
        .expect("timed out waiting for typing indicator")
        .unwrap()
        .unwrap();
    let typing_msg: ServerWsMessage =
        serde_json::from_str(typing_frame.to_text().unwrap()).unwrap();
    match typing_msg {
        ServerWsMessage::Typing {
            channel_id,
            principal_id,
            ..
        } => {
            assert_eq!(channel_id, "ch_general");
            assert_eq!(principal_id, login.principal.id);
        }
        other => panic!("expected Typing frame, got {other:?}"),
    }
}
