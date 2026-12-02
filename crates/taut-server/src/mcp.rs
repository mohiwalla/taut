use std::collections::BTreeMap;

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use taut_protocol::*;

use crate::error::ServerError;
use crate::state::{AppState, AuthSession};

#[derive(Debug, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

#[derive(Debug, Serialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
}

impl JsonRpcResponse {
    fn ok(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    fn err(id: Option<Value>, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

pub async fn mcp_handler(
    State(state): State<AppState>,
    AuthSession(session): AuthSession,
    Json(req): Json<JsonRpcRequest>,
) -> Json<JsonRpcResponse> {
    if req.jsonrpc != "2.0" {
        return Json(JsonRpcResponse::err(
            req.id,
            -32600,
            "Invalid Request: jsonrpc must be '2.0'",
        ));
    }

    match req.method.as_str() {
        "initialize" => Json(JsonRpcResponse::ok(
            req.id,
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "taut-workspace-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
        )),
        "notifications/initialized" => Json(JsonRpcResponse::ok(req.id, json!({}))),
        "tools/list" => Json(JsonRpcResponse::ok(
            req.id,
            json!({
                "tools": mcp_tool_definitions()
            }),
        )),
        "tools/call" => {
            let params = req.params.unwrap_or_else(|| json!({}));
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Json(JsonRpcResponse::err(
                    req.id,
                    -32602,
                    "missing tool 'name' in params",
                ));
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            match dispatch_tool(&state, &session, name, arguments).await {
                Ok(structured) => {
                    let text =
                        serde_json::to_string_pretty(&structured).unwrap_or_else(|_| "{}".into());
                    Json(JsonRpcResponse::ok(
                        req.id,
                        json!({
                            "content": [{ "type": "text", "text": text }],
                            "structuredContent": structured,
                            "isError": false
                        }),
                    ))
                }
                Err(ServerError::BadRequest(msg)) => {
                    Json(JsonRpcResponse::err(req.id, -32602, msg))
                }
                Err(e) => Json(JsonRpcResponse::ok(
                    req.id,
                    json!({
                        "content": [{ "type": "text", "text": e.to_string() }],
                        "isError": true
                    }),
                )),
            }
        }
        other => Json(JsonRpcResponse::err(
            req.id,
            -32601,
            format!("Method not found: {other}"),
        )),
    }
}

async fn dispatch_tool(
    state: &AppState,
    session: &crate::store::SessionContext,
    name: &str,
    args: Value,
) -> Result<Value, ServerError> {
    let ws_id = &session.workspace.id;
    let principal_id = &session.principal.id;

    match name {
        "list_channels" => {
            let parent_filter = args
                .get("parent_id")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let mut channels = state.store.list_channels(ws_id).await?;
            if let Some(pid) = parent_filter {
                channels.retain(|c| c.parent_id.as_deref() == Some(pid.as_str()));
            }
            Ok(json!({ "channels": channels }))
        }
        "read_messages" => {
            let channel_id = required_str(&args, "channel_id")?;
            let thread_root_id = args
                .get("thread_root_id")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            let messages = state
                .store
                .list_messages(
                    ws_id,
                    channel_id,
                    ListMessagesQuery {
                        thread_root_id,
                        before_seq: None,
                        limit,
                    },
                )
                .await?;
            Ok(json!({ "messages": messages }))
        }
        "post_message" => {
            let channel_id = required_str(&args, "channel_id")?.to_string();
            let blocks = extract_tool_blocks(&args)?;
            let (message, envelopes) = state
                .store
                .send_message(
                    ws_id,
                    principal_id,
                    SendMessageRequest {
                        channel_id,
                        thread_root_id: None,
                        client_nonce: None,
                        blocks,
                    },
                )
                .await?;
            state.hub.broadcast_envelopes(&envelopes);
            Ok(json!({ "message": message }))
        }
        "reply_thread" => {
            let channel_id = required_str(&args, "channel_id")?.to_string();
            let thread_root_id = required_str(&args, "thread_root_id")?.to_string();
            let blocks = extract_tool_blocks(&args)?;
            let (message, envelopes) = state
                .store
                .send_message(
                    ws_id,
                    principal_id,
                    SendMessageRequest {
                        channel_id,
                        thread_root_id: Some(thread_root_id),
                        client_nonce: None,
                        blocks,
                    },
                )
                .await?;
            state.hub.broadcast_envelopes(&envelopes);
            Ok(json!({ "message": message }))
        }
        "search_messages" => {
            let q = args
                .get("query")
                .or_else(|| args.get("q"))
                .and_then(Value::as_str)
                .ok_or_else(|| ServerError::BadRequest("missing 'query' argument".to_string()))?
                .to_string();
            let channel_id = args
                .get("channel_id")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            let hits = state
                .store
                .search_messages(ws_id, SearchQuery { q, channel_id, limit })
                .await?;
            Ok(json!({ "hits": hits }))
        }
        "post_approval_card" => {
            let channel_id = required_str(&args, "channel_id")?.to_string();
            let thread_root_id = args
                .get("thread_root_id")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let run_id = args
                .get("run_id")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(new_id);
            let approval_id = args
                .get("approval_id")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(new_id);
            let title = required_str(&args, "title")?.to_string();
            let description = required_str(&args, "description")?.to_string();
            let action_kind = args
                .get("action_kind")
                .and_then(Value::as_str)
                .unwrap_or("tool_action")
                .to_string();
            let scope = args
                .get("scope")
                .and_then(Value::as_str)
                .map(ToString::to_string);

            let card = MessageBlock::ApprovalCard {
                run_id,
                approval_id,
                title,
                description,
                action_kind,
                scope,
                status: ApprovalStatus::Pending,
                decided_by: None,
                decided_at: None,
            };
            let (message, envelopes) = state
                .store
                .send_message(
                    ws_id,
                    principal_id,
                    SendMessageRequest {
                        channel_id,
                        thread_root_id,
                        client_nonce: None,
                        blocks: vec![card],
                    },
                )
                .await?;
            state.hub.broadcast_envelopes(&envelopes);
            Ok(json!({ "message": message }))
        }
        "update_ui_profile" => {
            let existing = state.store.get_ui_profile(ws_id, principal_id).await?;
            let theme_name = args
                .get("theme_name")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or(existing.theme_name);
            let theme_tokens: BTreeMap<String, String> = match args.get("theme_tokens") {
                Some(v) => serde_json::from_value(v.clone())
                    .map_err(|e| ServerError::BadRequest(format!("invalid theme_tokens: {e}")))?,
                None => existing.theme_tokens,
            };
            let custom_css = args
                .get("custom_css")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or(existing.custom_css);
            let sidebar_width = args
                .get("sidebar_width")
                .and_then(Value::as_u64)
                .map(|v| v as u32)
                .unwrap_or(existing.sidebar_width);
            let thread_width = args
                .get("thread_width")
                .and_then(Value::as_u64)
                .map(|v| v as u32)
                .unwrap_or(existing.thread_width);
            let layout_tree: Option<LayoutNode> = match args.get("layout_tree") {
                Some(Value::Null) => None,
                Some(v) => Some(
                    serde_json::from_value(v.clone())
                        .map_err(|e| ServerError::BadRequest(format!("invalid layout_tree: {e}")))?,
                ),
                None => existing.layout_tree,
            };

            let (profile, envelopes) = state
                .store
                .update_ui_profile(
                    ws_id,
                    principal_id,
                    UpdateUiProfileRequest {
                        theme_name,
                        theme_tokens,
                        custom_css,
                        sidebar_width,
                        thread_width,
                        layout_tree,
                    },
                )
                .await?;
            state.hub.broadcast_envelopes(&envelopes);
            Ok(json!({ "profile": profile }))
        }
        unknown => Err(ServerError::BadRequest(format!(
            "unknown MCP tool '{unknown}'"
        ))),
    }
}

fn required_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, ServerError> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| ServerError::BadRequest(format!("missing required string argument '{key}'")))
}

fn extract_tool_blocks(args: &Value) -> Result<Vec<MessageBlock>, ServerError> {
    if let Some(blocks_val) = args.get("blocks") {
        let blocks: Vec<MessageBlock> = serde_json::from_value(blocks_val.clone())
            .map_err(|e| ServerError::BadRequest(format!("invalid blocks: {e}")))?;
        if !blocks.is_empty() {
            return Ok(blocks);
        }
    }
    if let Some(text) = args.get("text").and_then(Value::as_str)
        && !text.trim().is_empty()
    {
        return Ok(vec![MessageBlock::Markdown {
            text: text.to_string(),
        }]);
    }
    Err(ServerError::BadRequest(
        "provide either 'text' or non-empty 'blocks'".to_string(),
    ))
}

fn mcp_tool_definitions() -> Value {
    json!([
        {
            "name": "list_channels",
            "description": "List channels in the authenticated Taut workspace (including nested ltree paths).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "parent_id": { "type": "string", "description": "Optional parent channel ID filter" }
                }
            }
        },
        {
            "name": "read_messages",
            "description": "Read recent messages in a channel or thread.",
            "inputSchema": {
                "type": "object",
                "required": ["channel_id"],
                "properties": {
                    "channel_id": { "type": "string" },
                    "thread_root_id": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500 }
                }
            }
        },
        {
            "name": "post_message",
            "description": "Post a markdown or rich-block message to a channel.",
            "inputSchema": {
                "type": "object",
                "required": ["channel_id"],
                "properties": {
                    "channel_id": { "type": "string" },
                    "text": { "type": "string" },
                    "blocks": { "type": "array" }
                }
            }
        },
        {
            "name": "reply_thread",
            "description": "Post a reply inside an existing message thread.",
            "inputSchema": {
                "type": "object",
                "required": ["channel_id", "thread_root_id"],
                "properties": {
                    "channel_id": { "type": "string" },
                    "thread_root_id": { "type": "string" },
                    "text": { "type": "string" },
                    "blocks": { "type": "array" }
                }
            }
        },
        {
            "name": "search_messages",
            "description": "Search workspace messages by text, optionally scoped to one channel.",
            "inputSchema": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": { "type": "string" },
                    "channel_id": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                }
            }
        },
        {
            "name": "post_approval_card",
            "description": "Post an interactive agent approval card into a channel or thread.",
            "inputSchema": {
                "type": "object",
                "required": ["channel_id", "title", "description"],
                "properties": {
                    "channel_id": { "type": "string" },
                    "thread_root_id": { "type": "string" },
                    "run_id": { "type": "string" },
                    "approval_id": { "type": "string" },
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "action_kind": { "type": "string" },
                    "scope": { "type": "string" }
                }
            }
        },
        {
            "name": "update_ui_profile",
            "description": "Update the user's personal Taut UI theme, tokens, CSS, or pane layout.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "theme_name": { "type": "string" },
                    "theme_tokens": { "type": "object" },
                    "custom_css": { "type": "string" },
                    "sidebar_width": { "type": "integer" },
                    "thread_width": { "type": "integer" },
                    "layout_tree": { "type": ["object", "null"] }
                }
            }
        }
    ])
}
