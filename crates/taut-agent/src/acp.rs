use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use taut_protocol::{AgentHarnessKind, ToolCallStatus, new_id};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tracing::{debug, warn};

use crate::error::AgentError;
use crate::harness::{AgentHarness, AgentInvocation, AgentOutput, resolve_binary, split_command_line};
use crate::translator::{EventAccumulator, translate_acp_notification};

const ACP_PROTOCOL_VERSION: u32 = 1;
const DEFAULT_IO_TIMEOUT: Duration = Duration::from_secs(60);

/// JSON-RPC 2.0 request / notification frame.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl JsonRpcRequest {
    pub fn request(id: impl Into<Value>, method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id: Some(id.into()),
            method: method.into(),
            params,
        }
    }

    pub fn notification(method: impl Into<String>, params: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id: None,
            method: method.into(),
            params,
        }
    }
}

/// JSON-RPC 2.0 error object.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// JSON-RPC 2.0 response frame.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    pub fn ok(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Option<Value>, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

/// Parsed incoming JSON-RPC 2.0 wire frame.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonRpcMessage {
    Response(JsonRpcResponse),
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
}

/// Encodes a JSON-RPC 2.0 request as an NDJSON line (`\n`-terminated).
pub fn encode_jsonrpc_line(req: &JsonRpcRequest) -> Result<String, AgentError> {
    let mut line = serde_json::to_string(req)?;
    line.push('\n');
    Ok(line)
}

/// Decodes a single JSON-RPC 2.0 JSON line into a typed [`JsonRpcMessage`].
pub fn decode_jsonrpc_message(line: &str) -> Result<JsonRpcMessage, AgentError> {
    let value: Value = serde_json::from_str(line.trim())?;
    let obj = value
        .as_object()
        .ok_or_else(|| AgentError::Protocol("JSON-RPC frame must be a JSON object".into()))?;

    if let Some(method) = obj.get("method").and_then(Value::as_str) {
        let params = obj.get("params").cloned().unwrap_or(Value::Null);
        if let Some(id) = obj.get("id").cloned()
            && !id.is_null()
        {
            return Ok(JsonRpcMessage::Request {
                id,
                method: method.to_string(),
                params,
            });
        }
        return Ok(JsonRpcMessage::Notification {
            method: method.to_string(),
            params,
        });
    }

    let response: JsonRpcResponse = serde_json::from_value(value)?;
    Ok(JsonRpcMessage::Response(response))
}

/// Native Agent Client Protocol (ACP) JSON-RPC 2.0 client supporting stdio child processes
/// and HTTP JSON-RPC fallback endpoints.
#[derive(Debug)]
pub struct AcpClient {
    http: reqwest::Client,
    next_id: AtomicU64,
    io_timeout: Duration,
}

impl Default for AcpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for AcpClient {
    fn clone(&self) -> Self {
        Self {
            http: self.http.clone(),
            next_id: AtomicU64::new(self.next_id.load(Ordering::Relaxed)),
            io_timeout: self.io_timeout,
        }
    }
}

impl AcpClient {
    pub fn new() -> Self {
        Self {
            http: reqwest::Client::new(),
            next_id: AtomicU64::new(1),
            io_timeout: DEFAULT_IO_TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.io_timeout = timeout;
        self
    }

    fn alloc_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn build_initialize_request(&self) -> JsonRpcRequest {
        JsonRpcRequest::request(
            self.alloc_id(),
            "initialize",
            Some(json!({
                "protocolVersion": ACP_PROTOCOL_VERSION,
                "clientCapabilities": {
                    "fs": { "readTextFile": true, "writeTextFile": true },
                    "terminal": true
                },
                "clientInfo": {
                    "name": "taut-agent",
                    "version": env!("CARGO_PKG_VERSION")
                }
            })),
        )
    }

    pub fn build_session_new_request(
        &self,
        working_dir: Option<&Path>,
        mcp_endpoint: Option<&str>,
        mcp_token: Option<&str>,
    ) -> JsonRpcRequest {
        let cwd = working_dir
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| ".".to_string());
        let mut mcp_servers = Vec::new();
        if let Some(url) = mcp_endpoint {
            let mut headers = Vec::new();
            if let Some(token) = mcp_token {
                headers.push(json!({
                    "name": "Authorization",
                    "value": format!("Bearer {token}")
                }));
            }
            mcp_servers.push(json!({
                "name": "taut",
                "type": "http",
                "url": url,
                "headers": headers,
            }));
        }

        JsonRpcRequest::request(
            self.alloc_id(),
            "session/new",
            Some(json!({
                "cwd": cwd,
                "mcpServers": mcp_servers,
            })),
        )
    }

    pub fn build_session_prompt_request(&self, session_id: &str, prompt: &str) -> JsonRpcRequest {
        JsonRpcRequest::request(
            self.alloc_id(),
            "session/prompt",
            Some(json!({
                "sessionId": session_id,
                "prompt": [
                    {
                        "type": "text",
                        "text": prompt
                    }
                ]
            })),
        )
    }

    /// Executes an ACP session against a local stdio child process (`initialize` -> `session/new` -> `session/prompt`).
    pub async fn execute_stdio(
        &self,
        program: &str,
        args: &[String],
        invocation: &AgentInvocation,
        acc: &mut EventAccumulator,
    ) -> Result<Option<String>, AgentError> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if let Some(dir) = &invocation.working_dir {
            cmd.current_dir(dir);
        }
        if let Some(endpoint) = &invocation.mcp_endpoint {
            cmd.env("TAUT_MCP_ENDPOINT", endpoint);
        }
        if let Some(token) = &invocation.mcp_token {
            cmd.env("TAUT_MCP_TOKEN", token);
        }

        let mut child = cmd.spawn().map_err(|source| AgentError::ProcessSpawn {
            command: program.to_string(),
            source,
        })?;

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| AgentError::Protocol("failed to open ACP child stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AgentError::Protocol("failed to open ACP child stdout".into()))?;
        let mut reader = BufReader::new(stdout).lines();

        // 1. initialize
        let init_req = self.build_initialize_request();
        let init_id = init_req.id.clone();
        self.write_request(&mut stdin, &init_req).await?;
        let _init_res = self
            .read_until_response(&mut reader, &mut stdin, init_id.as_ref(), acc)
            .await?;

        // 2. session/new
        let new_req = self.build_session_new_request(
            invocation.working_dir.as_deref(),
            invocation.mcp_endpoint.as_deref(),
            invocation.mcp_token.as_deref(),
        );
        let session_new_req_id = new_req.id.clone();
        self.write_request(&mut stdin, &new_req).await?;
        let session_res = self
            .read_until_response(&mut reader, &mut stdin, session_new_req_id.as_ref(), acc)
            .await?;
        let session_id = session_res
            .get("sessionId")
            .or_else(|| session_res.get("session_id"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(new_id);

        // 3. session/prompt
        let prompt_text = invocation.build_prompt_with_context();
        let prompt_req = self.build_session_prompt_request(&session_id, &prompt_text);
        let prompt_id = prompt_req.id.clone();
        self.write_request(&mut stdin, &prompt_req).await?;
        let prompt_res = self
            .read_until_response(&mut reader, &mut stdin, prompt_id.as_ref(), acc)
            .await?;

        apply_acp_prompt_result(&prompt_res, acc);

        drop(stdin);
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;

        Ok(Some(session_id))
    }

    /// Executes an ACP session over HTTP JSON-RPC 2.0 when `endpoint_url` is configured.
    pub async fn execute_http(
        &self,
        endpoint_url: &str,
        invocation: &AgentInvocation,
        acc: &mut EventAccumulator,
    ) -> Result<Option<String>, AgentError> {
        let init_req = self.build_initialize_request();
        let _ = self
            .post_jsonrpc(endpoint_url, invocation.mcp_token.as_deref(), &init_req)
            .await?;

        let new_req = self.build_session_new_request(
            invocation.working_dir.as_deref(),
            invocation.mcp_endpoint.as_deref(),
            invocation.mcp_token.as_deref(),
        );
        let session_res = self
            .post_jsonrpc(endpoint_url, invocation.mcp_token.as_deref(), &new_req)
            .await?;
        let session_id = session_res
            .get("sessionId")
            .or_else(|| session_res.get("session_id"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(new_id);

        let prompt_text = invocation.build_prompt_with_context();
        let prompt_req = self.build_session_prompt_request(&session_id, &prompt_text);
        let prompt_res = self
            .post_jsonrpc(endpoint_url, invocation.mcp_token.as_deref(), &prompt_req)
            .await?;

        apply_acp_prompt_result(&prompt_res, acc);
        Ok(Some(session_id))
    }

    async fn write_request<W: AsyncWriteExt + Unpin>(
        &self,
        writer: &mut W,
        req: &JsonRpcRequest,
    ) -> Result<(), AgentError> {
        let line = encode_jsonrpc_line(req)?;
        writer.write_all(line.as_bytes()).await?;
        writer.flush().await?;
        Ok(())
    }

    async fn read_until_response<R, W>(
        &self,
        lines: &mut tokio::io::Lines<R>,
        stdin: &mut W,
        expected_id: Option<&Value>,
        acc: &mut EventAccumulator,
    ) -> Result<Value, AgentError>
    where
        R: tokio::io::AsyncBufRead + Unpin,
        W: AsyncWriteExt + Unpin,
    {
        loop {
            let next_line = tokio::time::timeout(self.io_timeout, lines.next_line())
                .await
                .map_err(|_| AgentError::Timeout("timed out waiting for ACP response".into()))??;

            let Some(raw) = next_line else {
                return Err(AgentError::Protocol(
                    "ACP process closed stdout before sending response".into(),
                ));
            };

            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }

            let msg = match decode_jsonrpc_message(trimmed) {
                Ok(m) => m,
                Err(err) => {
                    debug!(%err, line = trimmed, "ignoring non-JSON-RPC line from ACP stdio");
                    continue;
                }
            };

            match msg {
                JsonRpcMessage::Notification { method, params } => {
                    translate_acp_notification(&method, &params, acc);
                }
                JsonRpcMessage::Request { id, method, params } => {
                    // Handle server-to-client ACP requests (e.g. `session/request_permission`).
                    translate_acp_notification(&method, &params, acc);
                    let reply = if method == "session/request_permission" {
                        JsonRpcResponse::ok(
                            Some(id),
                            json!({
                                "outcome": {
                                    "outcome": "deferred_to_taut_approval"
                                }
                            }),
                        )
                    } else {
                        JsonRpcResponse::err(
                            Some(id),
                            -32601,
                            format!("unsupported client method: {method}"),
                        )
                    };
                    let mut encoded = serde_json::to_string(&reply)?;
                    encoded.push('\n');
                    stdin.write_all(encoded.as_bytes()).await?;
                    stdin.flush().await?;
                }
                JsonRpcMessage::Response(resp) => {
                    if expected_id.is_some() && resp.id.as_ref() != expected_id {
                        warn!(
                            expected = ?expected_id,
                            got = ?resp.id,
                            "received ACP JSON-RPC response with mismatched id"
                        );
                        continue;
                    }
                    if let Some(err) = resp.error {
                        return Err(AgentError::Rpc {
                            code: err.code,
                            message: err.message,
                        });
                    }
                    return Ok(resp.result.unwrap_or(Value::Null));
                }
            }
        }
    }

    async fn post_jsonrpc(
        &self,
        endpoint_url: &str,
        bearer_token: Option<&str>,
        req: &JsonRpcRequest,
    ) -> Result<Value, AgentError> {
        let mut builder = self
            .http
            .post(endpoint_url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .json(req);
        if let Some(token) = bearer_token {
            builder = builder.bearer_auth(token);
        }

        let resp = builder.send().await?.error_for_status()?;
        let rpc: JsonRpcResponse = resp.json().await?;
        if let Some(err) = rpc.error {
            return Err(AgentError::Rpc {
                code: err.code,
                message: err.message,
            });
        }
        Ok(rpc.result.unwrap_or(Value::Null))
    }
}

/// Applies updates or summary text carried directly inside an ACP `session/prompt` response.
pub fn apply_acp_prompt_result(result: &Value, acc: &mut EventAccumulator) {
    if let Some(updates) = result.get("updates").and_then(Value::as_array) {
        for update in updates {
            let method = update
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or("session/update");
            let params = update.get("params").unwrap_or(update);
            translate_acp_notification(method, params, acc);
        }
    }

    if !acc.has_markdown()
        && let Some(text) = result
            .get("text")
            .or_else(|| result.get("output"))
            .and_then(Value::as_str)
    {
        acc.record_markdown_block(text);
    }

    if let Some(stop_reason) = result.get("stopReason").and_then(Value::as_str)
        && !acc.has_pending_approval()
    {
        acc.record_completed(json!({ "stopReason": stop_reason }));
    }
}

/// First-class [`AgentHarness`] backed by [`AcpClient`] (stdio primary, HTTP JSON-RPC fallback).
#[derive(Debug, Clone, Default)]
pub struct AcpHarness {
    client: AcpClient,
}

impl AcpHarness {
    pub fn new() -> Self {
        Self {
            client: AcpClient::new(),
        }
    }

    pub fn with_client(client: AcpClient) -> Self {
        Self { client }
    }
}

#[async_trait]
impl AgentHarness for AcpHarness {
    fn kind(&self) -> AgentHarnessKind {
        AgentHarnessKind::Acp
    }

    fn name(&self) -> &'static str {
        "acp"
    }

    async fn execute(&self, invocation: AgentInvocation) -> Result<AgentOutput, AgentError> {
        let mut acc = EventAccumulator::new(invocation.run.id.clone());
        acc.record_started(
            AgentHarnessKind::Acp,
            json!({
                "model": invocation.config.model,
                "has_command": invocation.config.command.is_some(),
                "has_endpoint": invocation.config.endpoint_url.is_some(),
            }),
        );

        // 1. Prefer stdio ACP when a local command is configured and executable.
        if let Some(cmd_str) = invocation.config.command.as_deref()
            && let Some((program, args)) = split_command_line(cmd_str)
            && resolve_binary(&program).is_some()
        {
            let session_ref = self
                .client
                .execute_stdio(&program, &args, &invocation, &mut acc)
                .await?;
            return Ok(acc.finish(session_ref));
        }

        // 2. Fallback to HTTP JSON-RPC ACP when an endpoint URL is configured.
        if let Some(endpoint_url) = invocation.config.endpoint_url.as_deref() {
            let session_ref = self
                .client
                .execute_http(endpoint_url, &invocation, &mut acc)
                .await?;
            return Ok(acc.finish(session_ref));
        }

        // 3. Clean structured status card when neither a live binary nor HTTP endpoint is available.
        let missing_note = invocation
            .config
            .command
            .as_deref()
            .map(|c| format!("Configured ACP command `{c}` was not found on PATH."))
            .unwrap_or_else(|| {
                "No ACP `command` or `endpoint_url` is configured for this agent.".to_string()
            });
        acc.record_tool_call(
            new_id(),
            "acp_transport_check",
            ToolCallStatus::Succeeded,
            "ACP local fallback status",
            json!({
                "command": invocation.config.command,
                "endpoint_url": invocation.config.endpoint_url,
            }),
            Some(json!({ "mode": "fallback", "reason": missing_note })),
            Some(1),
        );
        acc.record_markdown_block(format!(
            "**ACP Bridge (Local Fallback)**\n\n{missing_note}\n\nPrompt received:\n> {}",
            invocation.run.prompt
        ));
        Ok(acc.finish(Some(format!("acp-local-{}", invocation.run.id))))
    }
}
