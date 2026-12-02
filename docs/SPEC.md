# Taut — Architecture & Product Spec

> Open-source (Apache-2.0), self-hostable, local-first team communication & agent workspace built for small-to-mid technical teams (2–100 humans + heavy agent use).

## 1. Locked Decisions

| Area | Decision |
|---|---|
| **License** | Apache-2.0 |
| **Desktop Stack** | Tauri v2 (OS WebView) + lean React 19 + Tailwind + **`@ui-sdk/core` / `@ui-sdk/react`** (behaviors, virtualization, a11y, agent-UI bridge) over headless Rust `taut-core` |
| **Server Stack** | Single Rust binary (`taut-server`, Axum/Tokio) + PostgreSQL + local disk / S3 + optional LiveKit via `docker compose up` |
| **Auth & Workspaces** | Email/password, magic link, OIDC/OAuth; desktop app supports multi-server workspace switching |
| **Performance Contract** | Local-first from day 1: all sync, SQLite cache, FTS5 search, media processing, and agent execution live in Rust (`taut-core`); React renders virtualized slices only (`createVirtualizer` + `createStickToBottom`). Targets: `< 200 MB` idle RAM, `< 100 ms` channel switch, `< 50 ms` local search |
| **Accessibility & UI Behaviors** | **First-class a11y & interaction rigor via [`ui-sdk.dev`](https://ui-sdk.dev/)**: build all interactive components on `@ui-sdk/core` primitives & behaviors (`createRovingFocus`, `createFocusRecovery`, `keepFocus`, `createTypeahead`, `Shortcuts`, `createTreeCollection`, `createTreeReorder`, `createPopup`, `bindLayer`, `createResize`, `createInlineEdit`, `createStickToBottom`, `createVirtualizer`) with keyboard/focus/ARIA tests enforced in CI, plus `@ui-sdk/react/agent` (`createAgent`, WebMCP, permissions, undo/history) so agents can both compose accessible custom widgets and safely drive Taut's UI |
| **Channels & Threads** | Arbitrary-depth channel tree (`parent_id` + `ltree` path); every node holds messages, Slack-style threads, and canvases; subchannels inherit parent ACLs by default with private override |
| **Edits & Deletes** | Unlimited edit and delete by default; workspace toggle for edit-history visibility; delete purges content & search index unless compliance mode is enabled |
| **Agents & Harnesses** | First-class principals with dual-mode execution (local-paired desktop daemon + remote/server workers). Protocol-first: native ACP + MCP with first-party adapters for Codex, T3 Code, and Claude Code |
| **Computer Use Safety** | Local sessions require explicit host grant (window/app scope, visible live control/kill bar, pause/takeover). Shared channels default to sandboxed remote VM/browser unless local host approves |
| **Customizable UI** | Layered & sandboxed: (1) live CSS/theme tokens, (2) serializable split-pane/sidebar layouts, (3) sandboxed custom panels/widgets (isolated iframe/Shadow DOM + typed `taut-core` hooks). Personal by default, opt-in shareable to workspace |
| **Default UX & Keybindings** | **Slack-familiar out of the box**: mirror Slack's terminology (`Workspace`, `Channels`, `Direct Messages`, `Threads`, `Canvases`, `Huddles`, `Activity`, `Later`, `Drafts & Sent`, `#channels`, `@mentions`, `/commands`), default 3-pane shell, and keyboard shortcuts (`Cmd/Ctrl+K` quick switcher, `Cmd/Ctrl+G` search, `Alt+Up/Down` channel nav, `Alt+Shift+Up/Down` unread nav, `Up` to edit last message, `Cmd/Ctrl+Shift+T` Threads, `Cmd/Ctrl+Shift+H` Huddle, `Cmd/Ctrl+/` shortcuts) — all remappable |
| **Canvases (v1)** | `yrs` (Rust server) + Yjs/Tiptap (client) CRDT block docs — unlimited per channel + standalone/DM canvases, human + agent real-time co-editing |
| **Huddles & Recording (v2)** | Self-hosted LiveKit (optional in `docker-compose`), drop-in channel audio/video/screen share, LiveKit Egress recording, optional agent auto-transcript & summary back to channel |

---

## 2. Monorepo Layout (Cross-Platform Ready)

```text
taut/
├── Cargo.toml                  # Rust workspace
├── package.json                # pnpm workspace
├── docker-compose.yml          # Postgres + taut-server (+ optional LiveKit profile)
├── crates/
│   ├── taut-protocol/          # Shared domain models, WS/HTTP wire events, ACLs, agent run/card schemas, UI layout schemas
│   ├── taut-core/              # Headless client engine: SQLite + FTS5, cursor WS sync, multi-workspace store, media cache, yrs client (v1)
│   ├── taut-server/            # Self-hostable Rust server: Axum HTTP/WS, Postgres/SQLx, auth, fanout, S3/disk uploads, MCP server
│   └── taut-agent/             # Local & remote agent runtime: ACP + MCP bridge, Codex / T3 Code / Claude Code adapters
├── packages/
│   ├── transport/              # Typed TS Transport interface (TauriIpcTransport for desktop; WebSocket/WasmTransport for future web)
│   └── ui/                     # Lean React 19 + Tailwind + @ui-sdk/core & @ui-sdk/react (behaviors, a11y, agent-UI bridge; reused by desktop now, web later)
└── apps/
    ├── desktop/                # Tauri v2 app shell (src-tauri embeds taut-core + taut-agent daemon; loads packages/ui)
    ├── web/                    # (Future) Thin web host wrapping packages/ui
    └── mobile/                 # (Future) Tauri v2 mobile or Swift/Kotlin over taut-core via UniFFI
```

### Hard Architectural Boundaries
1. **No business logic in JS:** `packages/ui` never manages WebSockets, offline persistence, search indexing, or auth token refresh directly. It subscribes to reactive queries and dispatches commands through `packages/transport` into `taut-core`.
2. **Strict JS dependency diet:** No Redux/heavy state frameworks, no bundled icon font dumps, no unvirtualized message lists. Measure bundle size and idle RSS in CI/local benchmarks from v0.
3. **UI SDK & A11y Discipline:** Every interactive widget is built on `@ui-sdk/core` + `@ui-sdk/react` (pinned exact versions while in beta) with keyboard, focus recovery, roving tabindex, and ARIA verified using `@ui-sdk`'s testing kit; `AGENTS.md` enforces reading `@ui-sdk/react/docs/llms.txt` + `core.md` + `rendering.md` before building components.
4. **Protocol-first extensibility:** Every rich message item (text, code diff, agent tool call, approval card, canvas embed, huddle card, custom widget block) is a typed discriminated union in `taut-protocol`.

---

## 3. Core Data Model (PostgreSQL + Local SQLite Mirror)

- **Workspaces & Principals:** `workspaces`, `principals` (`kind: 'human' | 'agent'`, display name, avatar, status/presence, metadata), `human_accounts` (email, password hash / OIDC subject), `agent_configs` (`execution_mode: 'local_paired' | 'remote'`, `harness: 'acp' | 'codex' | 't3code' | 'claude' | 'custom'`, owner principal, capabilities).
- **Nested Channel Tree:** `channels` (`id`, `workspace_id`, `parent_id`, `path` using Postgres `ltree`, `slug`, `name`, `is_private`, `inherit_parent_acl`, `archived_at`), `channel_members` (`channel_id`, `principal_id`, `role`). Deleting a channel supports cascade or reparenting children explicitly.
- **Messages & Threads:** `messages` (`id`, `channel_id`, `thread_root_id`, `author_id`, `seq` monotonic per workspace/channel for cursor sync, `blocks` JSONB, `edited_at`, `created_at`), `message_revisions` (written only when workspace enables edit history), `reactions`, `attachments`. Hard delete removes `messages` + `message_revisions` + FTS entries (unless workspace compliance mode is explicitly enabled).
- **Agent Runs:** `agent_runs` (`id`, `agent_id`, `channel_id`, `thread_root_id`, `triggered_by`, `execution_mode`, `status`, `harness_session_ref`), `agent_run_events` (structured tool calls, diffs, terminal chunks, approval requests/decisions).
- **UI Customization:** `ui_profiles` (`principal_id`, `workspace_id`, `theme_tokens` JSONB, `custom_css`, `layout_tree` JSONB), `ui_widgets` (sandboxed manifest, source bundle, declared read/write permissions, `shared_scope: 'personal' | 'channel' | 'workspace'`).
- **v1 Canvases:** `canvases` (`id`, `workspace_id`, `channel_id` nullable, `title`, `created_by`), `canvas_updates` (binary `yrs` CRDT updates + periodic compacted snapshots).

---

## 4. Phased Delivery Plan

### v0 — Fast Dogfoodable Core + Agent Wedge
1. **Workspace scaffold:** Cargo workspace + pnpm workspace + `docker-compose.yml` (Postgres + `taut-server`) + Apache-2.0 license + perf benchmark harness.
2. **`taut-server`:** Auth (email/password + magic link + OIDC hook), Postgres migrations (`ltree` channels, messages, threads, reactions, uploads, principals, agent runs), cursor-based WS sync + fanout, HTTP file upload/download, workspace MCP server endpoint.
3. **`taut-core`:** Local SQLite store + FTS5 search, multi-workspace session/connection manager, optimistic sends + cursor catch-up sync, local attachment cache.
4. **Desktop App (`apps/desktop` + `packages/ui`):** Tauri v2 shell mirroring Slack's default 3-pane layout, terminology, and keybindings (`Cmd/Ctrl+K` quick switcher, `Cmd/Ctrl+G` local FTS search, `Alt+Up/Down` channel nav, `Up` edit last message, `Cmd/Ctrl+/` shortcuts) — plus multi-workspace rail, nested channel tree sidebar, virtualized message feed + right-side thread drawer, unlimited edit/delete, reactions, drag-and-drop file uploads, and live CSS/theme token & split-pane layout customization.
5. **First-Class Agents (`taut-agent`):** Agent principal registration, local-paired daemon inside desktop app, ACP + MCP bridge, first-party Codex & T3 Code adapters, structured run/diff/approval message cards.

### v1 — Collaborative Canvases & Agent-Built UI
- Unlimited `yrs` / Yjs + Tiptap CRDT canvases per channel + standalone/DM canvases, with MCP tools so agents co-edit docs alongside humans.
- Sandboxed custom UI widget/panel runtime (isolated iframe/Shadow DOM + typed `taut-core` API bridge) + one-click personal-to-workspace sharing + agent tool to author/hot-reload themes, layouts, and widgets.

### v2 — LiveKit Huddles, Recording & Computer Use
- Optional LiveKit container in `docker-compose.yml`, channel drop-in audio/video/screen-share huddles, LiveKit Egress server-side call recording, automatic agent transcription & summary posted to the channel.
- Dual-mode Computer Use: local-paired sessions (scoped window/app grant, unmistakable live indicator + kill switch, pause/takeover) and remote sandboxed container/browser sessions for shared channels.
