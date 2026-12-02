pub mod acp;
pub mod adapters;
pub mod daemon;
pub mod error;
pub mod harness;
pub mod mcp_client;
pub mod translator;

pub use acp::{
    AcpClient, AcpHarness, JsonRpcError, JsonRpcMessage, JsonRpcRequest, JsonRpcResponse,
    decode_jsonrpc_message, encode_jsonrpc_line,
};
pub use adapters::{ClaudeCodeHarness, CodexHarness, CustomDemoHarness, T3CodeHarness};
pub use daemon::LocalAgentDaemon;
pub use error::AgentError;
pub use harness::{AgentHarness, AgentInvocation, AgentOutput};
pub use mcp_client::{
    McpClient, McpContentItem, McpImplementationInfo, McpInitializeResult, McpListToolsResult,
    McpToolCallResult, McpToolDefinition,
};
pub use translator::{
    EventAccumulator, count_diff_stats, infer_language_from_path, synthesize_unified_diff,
    translate_acp_notification, translate_claude_stream_json_line, translate_codex_jsonl_line,
};

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use serde_json::json;
    use taut_protocol::{
        AgentConfig, AgentExecutionMode, AgentHarnessKind, AgentRunEventKind, AgentRunStatus,
        ApprovalDecisionRequest, ApprovalStatus, MessageBlock, PresenceStatus, Principal,
        PrincipalKind, StartAgentRunRequest, ToolCallStatus, new_id,
    };

    use super::*;

    fn sample_agent_config(principal_id: &str, harness: AgentHarnessKind) -> AgentConfig {
        AgentConfig {
            principal_id: principal_id.to_string(),
            workspace_id: "ws_1".to_string(),
            owner_principal_id: "user_owner".to_string(),
            execution_mode: AgentExecutionMode::LocalPaired,
            harness,
            model: Some("test-model".to_string()),
            capabilities: vec!["code".to_string(), "ui".to_string()],
            endpoint_url: None,
            command: None,
        }
    }

    fn sample_principal(id: &str, handle: &str, kind: PrincipalKind) -> Principal {
        Principal {
            id: id.to_string(),
            workspace_id: "ws_1".to_string(),
            kind,
            handle: handle.to_string(),
            display_name: handle.to_string(),
            avatar_url: None,
            status: PresenceStatus::Online,
            status_text: None,
            metadata: json!({}),
            created_at: Utc::now(),
        }
    }

    #[test]
    fn acp_jsonrpc_framing_and_notification_parsing() {
        let client = AcpClient::new();
        let req = client.build_initialize_request();
        let encoded = encode_jsonrpc_line(&req).expect("encode JSON-RPC line");
        assert!(encoded.ends_with('\n'));
        assert!(encoded.contains("\"jsonrpc\":\"2.0\""));
        assert!(encoded.contains("\"method\":\"initialize\""));

        let decoded_req = decode_jsonrpc_message(&encoded).expect("decode JSON-RPC request");
        assert!(matches!(
            decoded_req,
            JsonRpcMessage::Request { ref method, .. } if method == "initialize"
        ));

        let resp_line = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#;
        let decoded_resp = decode_jsonrpc_message(resp_line).expect("decode response");
        assert!(matches!(decoded_resp, JsonRpcMessage::Response(r) if r.error.is_none()));

        let notif_line = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Hello from ACP"}}}}"#;
        let decoded_notif = decode_jsonrpc_message(notif_line).expect("decode notification");

        let mut acc = EventAccumulator::new("run_acp_1");
        if let JsonRpcMessage::Notification { method, params } = decoded_notif {
            translate_acp_notification(&method, &params, &mut acc);
        } else {
            panic!("expected notification frame");
        }

        // Tool call update with embedded diff
        translate_acp_notification(
            "session/update",
            &json!({
                "update": {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": "tc_1",
                    "toolName": "edit_file",
                    "title": "Edit search.rs",
                    "status": "completed",
                    "rawInput": { "path": "crates/taut-core/src/search.rs" },
                    "rawOutput": { "ok": true },
                    "durationMs": 42,
                    "content": [{
                        "type": "diff",
                        "path": "crates/taut-core/src/search.rs",
                        "oldText": "let x = 1;",
                        "newText": "let x = 2;\nlet y = 3;"
                    }]
                }
            }),
            &mut acc,
        );

        // Permission request
        translate_acp_notification(
            "session/request_permission",
            &json!({
                "approvalId": "perm_1",
                "title": "Write search.rs",
                "description": "Allow modifying search.rs",
                "actionKind": "file_write",
                "scope": "crates/taut-core/src/search.rs"
            }),
            &mut acc,
        );

        let output = acc.finish(Some("s1".to_string()));
        assert_eq!(output.status, AgentRunStatus::WaitingApproval);
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::Markdown { text } if text.contains("Hello from ACP")
        )));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::AgentToolCall {
                call_id,
                tool_name,
                status: ToolCallStatus::Succeeded,
                duration_ms: Some(42),
                ..
            } if call_id == "tc_1" && tool_name == "edit_file"
        )));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::CodeDiff {
                file_path,
                language: Some(lang),
                additions: 2,
                deletions: 1,
                ..
            } if file_path == "crates/taut-core/src/search.rs" && lang == "rust"
        )));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::ApprovalCard {
                approval_id,
                status: ApprovalStatus::Pending,
                ..
            } if approval_id == "perm_1"
        )));
    }

    #[test]
    fn codex_jsonl_translates_tool_call_diff_and_approval() {
        let mut acc = EventAccumulator::new("run_codex_1");
        let lines = [
            r#"{"type":"thread.started","thread_id":"thr_99"}"#,
            r#"{"type":"item.completed","item":{"id":"cmd_1","type":"command_execution","command":"cargo test","status":"completed","exit_code":0,"aggregated_output":"ok","duration_ms":120}}"#,
            r#"{"type":"item.completed","item":{"id":"chg_1","type":"file_change","path":"crates/taut-core/src/lib.rs","requires_approval":true,"changes":[{"path":"crates/taut-core/src/lib.rs","diff":"--- a/crates/taut-core/src/lib.rs\n+++ b/crates/taut-core/src/lib.rs\n@@ -1 +1,2 @@\n-pub fn old() {}\n+pub fn new_a() {}\n+pub fn new_b() {}"}]}}"#,
            r#"{"type":"item.completed","item":{"id":"msg_1","type":"agent_message","text":"Tests pass and patch is ready."}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":100,"output_tokens":45}}"#,
        ];

        let mut session = None;
        for line in lines {
            if let Some(sid) =
                translate_codex_jsonl_line(line, &mut acc).expect("parse codex line")
            {
                session = Some(sid);
            }
        }
        assert_eq!(session.as_deref(), Some("thr_99"));

        let output = acc.finish(session);
        assert_eq!(output.status, AgentRunStatus::WaitingApproval);
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::AgentToolCall {
                tool_name,
                status: ToolCallStatus::Succeeded,
                ..
            } if tool_name == "shell"
        )));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::CodeDiff {
                file_path,
                additions: 2,
                deletions: 1,
                ..
            } if file_path == "crates/taut-core/src/lib.rs"
        )));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::ApprovalCard {
                action_kind,
                status: ApprovalStatus::Pending,
                ..
            } if action_kind == "file_write"
        )));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::Markdown { text } if text.contains("Tests pass")
        )));
    }

    #[test]
    fn claude_stream_json_translates_tool_use_diff_and_approval() {
        let mut acc = EventAccumulator::new("run_claude_1");
        let lines = [
            r#"{"type":"system","subtype":"init","session_id":"cl_sess_7"}"#,
            r#"{"type":"assistant","session_id":"cl_sess_7","message":{"content":[{"type":"text","text":"Updating database query."},{"type":"tool_use","id":"toolu_1","name":"Edit","input":{"file_path":"crates/taut-core/src/db.rs","old_string":"LIMIT 10","new_string":"LIMIT 50\nOFFSET 0","requires_approval":true}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"patched","is_error":false}]}}"#,
            r#"{"type":"result","subtype":"success","session_id":"cl_sess_7","is_error":false,"result":"Done."}"#,
        ];

        let mut session = None;
        for line in lines {
            if let Some(sid) =
                translate_claude_stream_json_line(line, &mut acc).expect("parse claude line")
            {
                session = Some(sid);
            }
        }
        assert_eq!(session.as_deref(), Some("cl_sess_7"));

        let output = acc.finish(session);
        assert_eq!(output.status, AgentRunStatus::WaitingApproval);
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::AgentToolCall {
                call_id,
                tool_name,
                status: ToolCallStatus::Succeeded,
                ..
            } if call_id == "toolu_1" && tool_name == "Edit"
        )));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::CodeDiff {
                file_path,
                language: Some(lang),
                additions: 2,
                deletions: 1,
                ..
            } if file_path == "crates/taut-core/src/db.rs" && lang == "rust"
        )));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::ApprovalCard {
                approval_id,
                status: ApprovalStatus::Pending,
                ..
            } if approval_id == "toolu_1"
        )));
    }

    #[test]
    fn detects_agent_mentions_and_ignores_humans_and_emails() {
        let principals = vec![
            sample_principal("p_human", "alice", PrincipalKind::Human),
            sample_principal("p_codex", "codex", PrincipalKind::Agent),
            sample_principal("p_t3", "t3-code", PrincipalKind::Agent),
            sample_principal("p_claude", "claude_code", PrincipalKind::Agent),
        ];

        let text = "Hey @alice, email ops@codex.dev and ask @T3-Code, @codex, and @codex + (@claude_code) to review!";
        let mentions = LocalAgentDaemon::detect_mentions(text, &principals);
        assert_eq!(mentions, vec!["p_t3", "p_codex", "p_claude"]);
    }

    #[tokio::test]
    async fn daemon_run_lifecycle_and_approval_decision_flow() {
        let daemon = LocalAgentDaemon::new();
        let cfg = sample_agent_config("agent_demo", AgentHarnessKind::Custom);
        daemon.register_config(cfg.clone());
        assert_eq!(daemon.list_configs().len(), 1);

        let req = StartAgentRunRequest {
            agent_id: "agent_demo".to_string(),
            channel_id: "ch_eng".to_string(),
            thread_root_id: None,
            prompt: "Fix FTS5 prefix search".to_string(),
        };

        let (run, output) = daemon
            .start_run(req, "ws_1".to_string(), "user_1".to_string(), None, vec![])
            .await
            .expect("custom demo run succeeds");

        assert_eq!(run.status, AgentRunStatus::WaitingApproval);
        assert_eq!(output.status, AgentRunStatus::WaitingApproval);
        assert!(output.blocks.iter().any(|b| matches!(b, MessageBlock::Markdown { .. })));
        assert!(output.blocks.iter().any(|b| matches!(b, MessageBlock::AgentToolCall { .. })));
        assert!(output.blocks.iter().any(|b| matches!(b, MessageBlock::CodeDiff { .. })));

        let approval_id = output
            .blocks
            .iter()
            .find_map(|b| match b {
                MessageBlock::ApprovalCard { approval_id, .. } => Some(approval_id.clone()),
                _ => None,
            })
            .expect("approval card emitted");

        let decision = ApprovalDecisionRequest {
            run_id: run.id.clone(),
            approval_id: approval_id.clone(),
            approved: true,
            comment: Some("LGTM".to_string()),
        };

        let status = daemon
            .decide_approval(&decision)
            .expect("approval decision succeeds");
        assert_eq!(status, ApprovalStatus::Approved);

        let updated = daemon.get_run(&run.id).expect("run stored");
        assert_eq!(updated.status, AgentRunStatus::Completed);

        let events = daemon.get_run_events(&run.id).expect("events stored");
        assert!(
            events
                .iter()
                .any(|e| e.kind == AgentRunEventKind::ApprovalDecided)
        );

        // Deciding the same approval twice should fail with InvalidApprovalState.
        let dup = daemon.decide_approval(&decision);
        assert!(matches!(dup, Err(AgentError::InvalidApprovalState { .. })));
    }

    #[tokio::test]
    async fn daemon_t3_code_ui_customization_and_codex_claude_fallbacks() {
        let daemon = LocalAgentDaemon::new();

        // T3 Code UI customization proposal
        let t3_cfg = sample_agent_config("agent_t3", AgentHarnessKind::T3Code);
        let (t3_run, t3_out) = daemon
            .start_run(
                StartAgentRunRequest {
                    agent_id: "agent_t3".to_string(),
                    channel_id: "ch_design".to_string(),
                    thread_root_id: None,
                    prompt: "Switch to a compact dark theme with slimmer sidebar".to_string(),
                },
                "ws_1".to_string(),
                "user_1".to_string(),
                Some(t3_cfg),
                vec![],
            )
            .await
            .expect("t3 ui proposal succeeds");
        assert_eq!(t3_run.status, AgentRunStatus::WaitingApproval);
        assert!(t3_out.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::AgentToolCall { tool_name, .. } if tool_name == "update_ui_profile"
        )));
        assert!(t3_out.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::ApprovalCard { action_kind, .. } if action_kind == "update_ui_profile"
        )));

        // Codex fallback when binary is missing
        let mut codex_cfg = sample_agent_config("agent_codex", AgentHarnessKind::Codex);
        codex_cfg.command = Some("definitely-nonexistent-codex-bin-xyz".to_string());
        let (codex_run, codex_out) = daemon
            .start_run(
                StartAgentRunRequest {
                    agent_id: "agent_codex".to_string(),
                    channel_id: "ch_eng".to_string(),
                    thread_root_id: None,
                    prompt: "Audit SQLite queries".to_string(),
                },
                "ws_1".to_string(),
                "user_1".to_string(),
                Some(codex_cfg),
                vec![],
            )
            .await
            .expect("codex fallback succeeds");
        assert_eq!(codex_run.status, AgentRunStatus::Completed);
        assert!(codex_out.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::Markdown { text } if text.contains("Codex (Local Fallback)")
        )));

        // Claude Code fallback when binary is missing
        let mut claude_cfg = sample_agent_config("agent_claude", AgentHarnessKind::ClaudeCode);
        claude_cfg.command = Some("definitely-nonexistent-claude-bin-xyz".to_string());
        let (claude_run, claude_out) = daemon
            .start_run(
                StartAgentRunRequest {
                    agent_id: "agent_claude".to_string(),
                    channel_id: "ch_eng".to_string(),
                    thread_root_id: None,
                    prompt: "Summarize workspace".to_string(),
                },
                "ws_1".to_string(),
                "user_1".to_string(),
                Some(claude_cfg),
                vec![],
            )
            .await
            .expect("claude fallback succeeds");
        assert_eq!(claude_run.status, AgentRunStatus::Completed);
        assert!(claude_out.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::Markdown { text } if text.contains("Claude Code (Local Fallback)")
        )));
    }

    #[test]
    fn mcp_client_request_and_response_serialization() {
        let client = McpClient::new(
            "http://127.0.0.1:4100/mcp",
            Some("secret-bearer-token".to_string()),
        );
        assert_eq!(client.endpoint_url(), "http://127.0.0.1:4100/mcp");
        assert_eq!(client.bearer_token(), Some("secret-bearer-token"));

        let init_req = client.build_initialize_request();
        let init_json = serde_json::to_value(&init_req).expect("serialize init");
        assert_eq!(init_json["jsonrpc"], "2.0");
        assert_eq!(init_json["method"], "initialize");
        assert_eq!(init_json["params"]["clientInfo"]["name"], "taut-agent");

        let list_req = client.build_list_tools_request();
        assert_eq!(list_req.method, "tools/list");

        let call_req = client.build_call_tool_request(
            "post_message",
            json!({ "channel_id": "ch_1", "text": "Hello from agent" }),
        );
        let call_json = serde_json::to_value(&call_req).expect("serialize call");
        assert_eq!(call_json["method"], "tools/call");
        assert_eq!(call_json["params"]["name"], "post_message");
        assert_eq!(call_json["params"]["arguments"]["channel_id"], "ch_1");

        // Response deserialization
        let list_resp: JsonRpcResponse = serde_json::from_value(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "tools": [{
                    "name": "update_ui_profile",
                    "description": "Update workspace UI profile",
                    "inputSchema": { "type": "object" }
                }]
            }
        }))
        .expect("deserialize list response");
        let list_val = mcp_client::parse_rpc_response(list_resp).expect("unwrap list result");
        let list_parsed: McpListToolsResult =
            serde_json::from_value(list_val).expect("parse tools");
        assert_eq!(list_parsed.tools.len(), 1);
        assert_eq!(list_parsed.tools[0].name, "update_ui_profile");

        let call_resp: JsonRpcResponse = serde_json::from_value(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "result": {
                "content": [{ "type": "text", "text": "Message posted" }],
                "isError": false,
                "structuredContent": { "message_id": new_id() }
            }
        }))
        .expect("deserialize call response");
        let call_val = mcp_client::parse_rpc_response(call_resp).expect("unwrap call result");
        let call_parsed: McpToolCallResult =
            serde_json::from_value(call_val).expect("parse tool call result");
        assert!(!call_parsed.is_error);
        assert!(matches!(
            call_parsed.content.first(),
            Some(McpContentItem::Text { text }) if text == "Message posted"
        ));

        let err_resp = JsonRpcResponse::err(Some(json!(4)), -32602, "invalid params");
        let err = mcp_client::parse_rpc_response(err_resp).expect_err("expected RPC error");
        assert!(matches!(err, AgentError::Rpc { code: -32602, .. }));
    }

    #[tokio::test]
    async fn daemon_approval_denial_cancels_run_and_updates_card() {
        let daemon = LocalAgentDaemon::new();
        let cfg = sample_agent_config("agent_demo_deny", AgentHarnessKind::Custom);
        daemon.register_config(cfg);

        let (run, output) = daemon
            .start_run(
                StartAgentRunRequest {
                    agent_id: "agent_demo_deny".to_string(),
                    channel_id: "ch_1".to_string(),
                    thread_root_id: None,
                    prompt: "Update search query".to_string(),
                },
                "ws_1".to_string(),
                "user_1".to_string(),
                None,
                vec![],
            )
            .await
            .expect("run succeeds");

        let approval_id = output
            .blocks
            .iter()
            .find_map(|b| match b {
                MessageBlock::ApprovalCard { approval_id, .. } => Some(approval_id.clone()),
                _ => None,
            })
            .expect("approval card");

        let decision = ApprovalDecisionRequest {
            run_id: run.id.clone(),
            approval_id: approval_id.clone(),
            approved: false,
            comment: Some("Not now".to_string()),
        };

        let status = daemon.decide_approval(&decision).expect("deny succeeds");
        assert_eq!(status, ApprovalStatus::Denied);

        let updated = daemon.get_run(&run.id).expect("run exists");
        assert_eq!(updated.status, AgentRunStatus::Cancelled);

        let blocks = daemon.get_run_blocks(&run.id).expect("blocks exist");
        assert!(blocks.iter().any(|b| matches!(
            b,
            MessageBlock::ApprovalCard {
                approval_id: id,
                status: ApprovalStatus::Denied,
                decided_at: Some(_),
                ..
            } if id == &approval_id
        )));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn acp_stdio_roundtrip_with_mock_process() {
        // Minimal POSIX shell mock ACP server over stdio JSON-RPC 2.0 (no inner single quotes).
        let script = r#"
while IFS= read -r line; do
  case "$line" in
    *initialize*)
      printf "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":1,\"agentInfo\":{\"name\":\"mock-acp\"}}}\n"
      ;;
    *session/new*)
      printf "{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"sessionId\":\"acp_sess_42\"}}\n"
      ;;
    *session/prompt*)
      printf "{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"acp_sess_42\",\"update\":{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"Mock ACP reply\"}}}}\n"
      printf "{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"acp_sess_42\",\"update\":{\"sessionUpdate\":\"diff\",\"path\":\"src/main.rs\",\"oldText\":\"fn a(){}\",\"newText\":\"fn b(){}\"}}}\n"
      printf "{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"stopReason\":\"end_turn\"}}\n"
      exit 0
      ;;
  esac
done
"#;
        let mut cfg = sample_agent_config("agent_acp", AgentHarnessKind::Acp);
        cfg.command = Some(format!("/bin/sh -c '{script}'"));

        let daemon = LocalAgentDaemon::new();
        let (run, output) = daemon
            .start_run(
                StartAgentRunRequest {
                    agent_id: "agent_acp".to_string(),
                    channel_id: "ch_1".to_string(),
                    thread_root_id: None,
                    prompt: "Test ACP stdio".to_string(),
                },
                "ws_1".to_string(),
                "user_1".to_string(),
                Some(cfg),
                vec![],
            )
            .await
            .expect("ACP stdio run succeeds");

        assert_eq!(run.status, AgentRunStatus::Completed);
        assert_eq!(run.harness_session_ref.as_deref(), Some("acp_sess_42"));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::Markdown { text } if text.contains("Mock ACP reply")
        )));
        assert!(output.blocks.iter().any(|b| matches!(
            b,
            MessageBlock::CodeDiff {
                file_path,
                additions: 1,
                deletions: 1,
                ..
            } if file_path == "src/main.rs"
        )));
    }

    #[tokio::test]
    async fn mcp_client_live_http_roundtrip() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local test port");
        let addr = listener.local_addr().expect("local addr");

        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut buf = vec![0u8; 8192];
                let n = socket.read(&mut buf).await.expect("read request");
                let req_text = String::from_utf8_lossy(&buf[..n]);
                assert!(
                    req_text.contains("authorization: Bearer test-tok")
                        || req_text.contains("Authorization: Bearer test-tok"),
                    "missing bearer header in request: {req_text}"
                );
                let body_str = req_text
                    .split("\r\n\r\n")
                    .nth(1)
                    .unwrap_or("{}");
                let req_json: serde_json::Value =
                    serde_json::from_str(body_str).expect("parse rpc body");
                let id = req_json["id"].clone();
                let method = req_json["method"].as_str().unwrap_or("");

                let result = match method {
                    "initialize" => json!({
                        "protocolVersion": "2025-03-26",
                        "capabilities": { "tools": {} },
                        "serverInfo": { "name": "taut-server", "version": "0.1.0" }
                    }),
                    "tools/list" => json!({
                        "tools": [{
                            "name": "post_message",
                            "description": "Post a message to a channel",
                            "inputSchema": { "type": "object" }
                        }]
                    }),
                    "tools/call" => json!({
                        "content": [{ "type": "text", "text": "ok" }],
                        "isError": false
                    }),
                    _ => json!({}),
                };

                let resp_body = serde_json::to_string(&json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": result,
                }))
                .expect("serialize resp");
                let http_resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                socket
                    .write_all(http_resp.as_bytes())
                    .await
                    .expect("write resp");
            }
        });

        let client = McpClient::new(format!("http://{addr}/mcp"), Some("test-tok".to_string()));
        let init = client.initialize().await.expect("initialize");
        assert_eq!(
            init.server_info.as_ref().map(|s| s.name.as_str()),
            Some("taut-server")
        );

        let tools = client.list_tools().await.expect("list_tools");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "post_message");

        let call = client
            .call_tool("post_message", json!({ "channel_id": "ch_1" }))
            .await
            .expect("call_tool");
        assert!(!call.is_error);

        server.await.expect("server task finished cleanly");
    }
}
