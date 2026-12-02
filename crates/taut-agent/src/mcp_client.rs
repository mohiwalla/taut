use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::acp::{JsonRpcRequest, JsonRpcResponse};
use crate::error::AgentError;

pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// MCP client/server implementation descriptor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpImplementationInfo {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Result of an MCP `initialize` handshake.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpInitializeResult {
    pub protocol_version: String,
    #[serde(default)]
    pub capabilities: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_info: Option<McpImplementationInfo>,
}

/// Tool schema returned by MCP `tools/list`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDefinition {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, alias = "input_schema")]
    pub input_schema: Value,
}

/// Response wrapper for MCP `tools/list`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpListToolsResult {
    #[serde(default)]
    pub tools: Vec<McpToolDefinition>,
}

/// Content item returned inside an MCP `tools/call` response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpContentItem {
    Text {
        text: String,
    },
    #[serde(other)]
    Other,
}

/// Result returned by MCP `tools/call`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpToolCallResult {
    #[serde(default)]
    pub content: Vec<McpContentItem>,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<Value>,
}

/// Native async JSON-RPC 2.0 HTTP client targeting `taut-server`'s `/mcp` endpoint.
#[derive(Debug)]
pub struct McpClient {
    endpoint_url: String,
    bearer_token: Option<String>,
    http: reqwest::Client,
    next_id: AtomicU64,
}

impl Clone for McpClient {
    fn clone(&self) -> Self {
        Self {
            endpoint_url: self.endpoint_url.clone(),
            bearer_token: self.bearer_token.clone(),
            http: self.http.clone(),
            next_id: AtomicU64::new(self.next_id.load(Ordering::Relaxed)),
        }
    }
}

impl McpClient {
    pub fn new(endpoint_url: impl Into<String>, bearer_token: Option<String>) -> Self {
        Self {
            endpoint_url: endpoint_url.into(),
            bearer_token,
            http: reqwest::Client::new(),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn with_http_client(
        endpoint_url: impl Into<String>,
        bearer_token: Option<String>,
        http: reqwest::Client,
    ) -> Self {
        Self {
            endpoint_url: endpoint_url.into(),
            bearer_token,
            http,
            next_id: AtomicU64::new(1),
        }
    }

    pub fn endpoint_url(&self) -> &str {
        &self.endpoint_url
    }

    pub fn bearer_token(&self) -> Option<&str> {
        self.bearer_token.as_deref()
    }

    fn alloc_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Builds a JSON-RPC 2.0 `initialize` request for MCP.
    pub fn build_initialize_request(&self) -> JsonRpcRequest {
        JsonRpcRequest::request(
            self.alloc_id(),
            "initialize",
            Some(json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {
                    "name": "taut-agent",
                    "version": env!("CARGO_PKG_VERSION"),
                }
            })),
        )
    }

    /// Builds a JSON-RPC 2.0 `tools/list` request for MCP.
    pub fn build_list_tools_request(&self) -> JsonRpcRequest {
        JsonRpcRequest::request(self.alloc_id(), "tools/list", Some(json!({})))
    }

    /// Builds a JSON-RPC 2.0 `tools/call` request for MCP.
    pub fn build_call_tool_request(&self, name: &str, arguments: Value) -> JsonRpcRequest {
        JsonRpcRequest::request(
            self.alloc_id(),
            "tools/call",
            Some(json!({
                "name": name,
                "arguments": arguments,
            })),
        )
    }

    /// Performs the MCP `initialize` handshake against the configured `/mcp` endpoint.
    pub async fn initialize(&self) -> Result<McpInitializeResult, AgentError> {
        let req = self.build_initialize_request();
        let value = self.send_rpc(&req).await?;
        Ok(serde_json::from_value(value)?)
    }

    /// Lists available tools from the MCP server (`tools/list`).
    pub async fn list_tools(&self) -> Result<Vec<McpToolDefinition>, AgentError> {
        let req = self.build_list_tools_request();
        let value = self.send_rpc(&req).await?;
        let parsed: McpListToolsResult = serde_json::from_value(value)?;
        Ok(parsed.tools)
    }

    /// Invokes a named MCP tool (`tools/call`) with JSON arguments.
    pub async fn call_tool(
        &self,
        name: &str,
        arguments: Value,
    ) -> Result<McpToolCallResult, AgentError> {
        let req = self.build_call_tool_request(name, arguments);
        let value = self.send_rpc(&req).await?;
        Ok(serde_json::from_value(value)?)
    }

    async fn send_rpc(&self, req: &JsonRpcRequest) -> Result<Value, AgentError> {
        let mut builder = self
            .http
            .post(&self.endpoint_url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .json(req);
        if let Some(token) = &self.bearer_token {
            builder = builder.bearer_auth(token);
        }

        let response = builder.send().await?.error_for_status()?;
        let rpc: JsonRpcResponse = response.json().await?;
        parse_rpc_response(rpc)
    }
}

/// Extracts the JSON `result` from a [`JsonRpcResponse`] or converts `error` into [`AgentError::Rpc`].
pub fn parse_rpc_response(rpc: JsonRpcResponse) -> Result<Value, AgentError> {
    if let Some(err) = rpc.error {
        return Err(AgentError::Rpc {
            code: err.code,
            message: err.message,
        });
    }
    Ok(rpc.result.unwrap_or(Value::Null))
}
