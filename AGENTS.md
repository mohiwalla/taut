# AGENTS.md — Taut Engineering Rules

## Architecture Contract
1. **No business logic in JS:** `packages/ui` never manages WebSockets, offline persistence, SQLite/FTS5 indexing, or auth token refresh directly. It reads state and dispatches commands through `packages/transport` into Rust `taut-core` (or `HttpWsTransport` for browser/web preview).
2. **Performance budget:** Target `< 200 MB` idle desktop RAM, `< 100 ms` channel switch, `< 50 ms` local FTS5 search. Keep JS dependencies lean—no Redux, no unvirtualized message lists, no icon-font dumps.
3. **Protocol-first:** All domain models, WS sync envelopes, ACLs, agent run events, and rich `MessageBlock` variants live in `crates/taut-protocol` and are mirrored in `packages/transport`.

## UI SDK & Accessibility Workflow (Mandatory)
Every interactive UI component in `packages/ui` MUST be built on `@ui-sdk/core` and `@ui-sdk/react` (exact pinned beta versions).

Before creating or modifying components in `packages/ui`:
1. Read `node_modules/@ui-sdk/react/docs/llms.txt` (or inspect `node_modules/@ui-sdk/core` and `node_modules/@ui-sdk/react` docs/types on disk).
2. Read `core.md` and `rendering.md` from `@ui-sdk/react/docs/` when present.
3. Use `@ui-sdk/core` behaviors for roving focus, tree navigation/reordering, popups, layers, resizing, virtualization, stick-to-bottom, inline edit, typeahead, focus recovery, and keyboard shortcuts.
4. Expose safe UI actions to agents via `@ui-sdk/react/agent` (or the agent bridge in `packages/ui/src/agent/`) with undo/history and explicit permissions.
5. Verify keyboard navigation, focus recovery, and ARIA roles in Vitest (`pnpm --filter @taut/ui test`).

## Slack-Familiar UX & Keybindings
Preserve default Slack terminology (`Workspace`, `Channels`, `Direct Messages`, `Threads`, `Canvases`, `Huddles`, `Activity`, `Later`, `Drafts & Sent`, `#channels`, `@mentions`, `/commands`) and default keybindings (`Cmd/Ctrl+K`, `Cmd/Ctrl+G`, `Alt+Up/Down`, `Alt+Shift+Up/Down`, `Up` to edit last message, `Cmd/Ctrl+Shift+T`, `Cmd/Ctrl+Shift+H`, `Cmd/Ctrl+/`). All shortcuts must remain remappable.

## Verification
- Rust workspace: `cargo test --workspace`
- Frontend & a11y tests: `pnpm -r typecheck && pnpm -r test && pnpm -r build`
- Benchmark harness: `./scripts/bench.sh`
