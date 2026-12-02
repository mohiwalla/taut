pub mod auth;
pub mod error;
pub mod mcp;
pub mod routes;
pub mod state;
pub mod store;
pub mod ws;

use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, patch, post};
use axum::Router;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

use crate::state::AppState;

/// Builds the complete Axum router for `taut-server`.
pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(routes::health))
        // Auth & OIDC
        .route("/api/v1/auth/providers", get(routes::list_auth_providers))
        .route("/api/v1/auth/register", post(routes::register))
        .route("/api/v1/auth/login", post(routes::login))
        .route("/api/v1/auth/magic-link", post(routes::request_magic_link))
        .route(
            "/api/v1/auth/magic-link/verify",
            post(routes::verify_magic_link),
        )
        .route(
            "/api/v1/auth/oidc/{provider}/start",
            get(routes::oidc_start),
        )
        .route(
            "/api/v1/auth/oidc/{provider}/callback",
            get(routes::oidc_callback),
        )
        // Channels
        .route(
            "/api/v1/channels",
            get(routes::list_channels).post(routes::create_channel),
        )
        .route("/api/v1/channels/{id}/move", post(routes::move_channel))
        .route("/api/v1/channels/{id}", delete(routes::delete_channel))
        // Messages, Threads & Reactions
        .route(
            "/api/v1/channels/{id}/messages",
            get(routes::list_messages).post(routes::send_message),
        )
        .route(
            "/api/v1/messages/{id}",
            patch(routes::edit_message).delete(routes::delete_message),
        )
        .route(
            "/api/v1/messages/{id}/revisions",
            get(routes::list_message_revisions),
        )
        .route(
            "/api/v1/messages/{id}/reactions",
            post(routes::toggle_reaction),
        )
        // Search
        .route("/api/v1/search", get(routes::search_messages))
        // Attachments
        .route(
            "/api/v1/channels/{id}/attachments",
            post(routes::upload_attachment),
        )
        .route("/api/v1/attachments/{id}", get(routes::download_attachment))
        // Agents
        .route("/api/v1/agents", post(routes::register_agent))
        .route("/api/v1/agents/runs", post(routes::start_agent_run))
        .route("/api/v1/agents/approvals", post(routes::decide_approval))
        // UI Profile
        .route(
            "/api/v1/ui-profile",
            get(routes::get_ui_profile).put(routes::update_ui_profile),
        )
        // Sync & WebSocket
        .route("/api/v1/sync/pull", get(routes::sync_pull))
        .route("/ws", get(ws::ws_handler))
        // Workspace MCP Server
        .route("/mcp", post(mcp::mcp_handler))
        .layer(DefaultBodyLimit::max(50 * 1024 * 1024))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
