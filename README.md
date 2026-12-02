# Taut

Open-source (Apache-2.0), self-hostable, local-first team communication & agent workspace.

## Architecture
- **`crates/taut-protocol`** — Shared domain models, `ltree` nested channels, cursor WS sync envelopes, rich `MessageBlock` unions, agent run & UI profile schemas.
- **`crates/taut-core`** — Headless local-first Rust engine (SQLite + FTS5 search, multi-workspace store, optimistic sends, cursor catch-up sync, local attachment cache).
- **`crates/taut-server`** — Single-binary Axum/Tokio server (PostgreSQL/SQLx with `ltree` migrations, email/password + magic link + OIDC hooks, WS fanout, file uploads, workspace `/mcp` server).
- **`crates/taut-agent`** — Local-paired & remote agent runtime (ACP + MCP bridge, first-party Codex, T3 Code, and Claude Code adapters, approval/diff card streaming).
- **`packages/transport`** — Typed TypeScript transport interface (`TauriIpcTransport`, `HttpWsTransport`, `MockTransport`).
- **`packages/ui`** — Lean React 19 + Tailwind + `@ui-sdk/core` / `@ui-sdk/react` Slack-familiar 3-pane desktop UI with nested channel trees, virtualized feeds, inline edits/deletes, live CSS/theme & split-pane customization, and `@ui-sdk/react/agent` bridge.
- **`apps/desktop`** — Tauri v2 desktop app embedding `taut-core` + `taut-agent` local daemon.

## Quickstart
```bash
# Self-hosted server (Postgres + taut-server)
docker compose up -d

# Or zero-Docker local dev server (in-memory store with demo seed)
cargo run -p taut-server -- --dev-memory

# Run Rust tests (includes FTS5 latency & sync tests)
cargo test --workspace

# Run UI + accessibility tests and desktop Vite dev server
pnpm install
pnpm test
pnpm dev:ui
```
