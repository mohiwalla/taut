import { describe, expect, it, vi } from "vitest";
import { MockTransport } from "../mock";
import type { LayoutNode, SyncEnvelope } from "../types";

describe("MockTransport", () => {
  describe("multi-workspace switching & onboarding", () => {
    it("lists seeded workspaces and returns distinct snapshots per workspace", async () => {
      const transport = new MockTransport();

      const workspaces = await transport.listWorkspaces();
      expect(workspaces).toHaveLength(2);
      expect(workspaces.map((w) => w.id)).toEqual(["ws_taut_hq", "ws_oss_lab"]);

      const hq = await transport.getWorkspaceSnapshot("ws_taut_hq");
      expect(hq.workspace.name).toBe("Taut Engineering");
      expect(hq.current_principal.handle).toBe("kamal");
      expect(hq.principals.length).toBeGreaterThanOrEqual(4);
      expect(hq.agent_configs.length).toBe(2);
      expect(hq.channels.some((c) => c.path === "engineering.backend.sync")).toBe(true);
      expect(hq.ui_profile.theme_name).toBe("taut-dark");

      const lab = await transport.getWorkspaceSnapshot("ws_oss_lab");
      expect(lab.workspace.name).toBe("Open Agent Lab");
      expect(lab.channels.map((c) => c.id)).toEqual(["ch_lab_general"]);
      expect(lab.ui_profile.theme_name).toBe("taut-emerald");

      await expect(transport.getWorkspaceSnapshot("ws_missing")).rejects.toThrow(
        "Unknown workspace ws_missing",
      );
    });

    it("connects a new workspace and switches cleanly into it", async () => {
      const transport = new MockTransport();

      const snapshot = await transport.connectWorkspace({
        server_url: "https://team.example.com",
        email: "alex@example.com",
        password: "secret",
        display_name: "Alex Rivera",
        workspace_name: "Acme Core",
        register: true,
      });

      expect(snapshot.workspace.name).toBe("Acme Core");
      expect(snapshot.workspace.slug).toBe("acme_core");
      expect(snapshot.workspace.server_url).toBe("https://team.example.com");
      expect(snapshot.current_principal.display_name).toBe("Alex Rivera");
      expect(snapshot.channels).toHaveLength(1);
      expect(snapshot.channels[0]?.slug).toBe("general");

      const workspaces = await transport.listWorkspaces();
      expect(workspaces).toHaveLength(3);
      expect(workspaces.some((w) => w.id === snapshot.workspace.id)).toBe(true);
    });
  });

  describe("nested channels: create, move, cascade delete, reparent delete", () => {
    it("creates root and nested channels with computed ltree paths", async () => {
      const transport = new MockTransport();

      const root = await transport.createChannel({
        workspace_id: "ws_taut_hq",
        name: "Product Launch",
        topic: "Release coordination",
      });
      expect(root.parent_id).toBeNull();
      expect(root.slug).toBe("product_launch");
      expect(root.path).toBe("product_launch");

      const child = await transport.createChannel({
        workspace_id: "ws_taut_hq",
        parent_id: root.id,
        name: "Beta Feedback",
        is_private: true,
        inherit_parent_acl: false,
      });
      expect(child.parent_id).toBe(root.id);
      expect(child.slug).toBe("beta_feedback");
      expect(child.path).toBe("product_launch.beta_feedback");
      expect(child.is_private).toBe(true);
      expect(child.inherit_parent_acl).toBe(false);

      const channels = await transport.listChannels("ws_taut_hq");
      expect(channels.some((c) => c.id === child.id)).toBe(true);
    });

    it("moves a channel and rewrites paths for all nested descendants", async () => {
      const transport = new MockTransport();

      // Move engineering.backend (with child engineering.backend.sync) under general
      const moved = await transport.moveChannel("ws_taut_hq", "ch_backend", "ch_general");
      expect(moved.parent_id).toBe("ch_general");
      expect(moved.path).toBe("general.backend");

      let channels = await transport.listChannels("ws_taut_hq");
      const syncChannel = channels.find((c) => c.id === "ch_sync");
      expect(syncChannel?.parent_id).toBe("ch_backend");
      expect(syncChannel?.path).toBe("general.backend.sync");

      // Move backend back to top-level root
      const promoted = await transport.moveChannel("ws_taut_hq", "ch_backend", null);
      expect(promoted.parent_id).toBeNull();
      expect(promoted.path).toBe("backend");

      channels = await transport.listChannels("ws_taut_hq");
      expect(channels.find((c) => c.id === "ch_sync")?.path).toBe("backend.sync");
    });

    it("cascade deletes a channel, its descendants, and all their messages", async () => {
      const transport = new MockTransport();
      const events: SyncEnvelope[] = [];
      transport.subscribe((env) => events.push(env));

      await transport.sendMessage({
        workspace_id: "ws_taut_hq",
        channel_id: "ch_backend",
        blocks: [{ type: "markdown", text: "backend-only note" }],
      });
      await transport.sendMessage({
        workspace_id: "ws_taut_hq",
        channel_id: "ch_sync",
        blocks: [{ type: "markdown", text: "sync-descendant note" }],
      });

      await transport.deleteChannel("ws_taut_hq", "ch_backend", "cascade");

      const channels = await transport.listChannels("ws_taut_hq");
      expect(channels.some((c) => c.id === "ch_backend")).toBe(false);
      expect(channels.some((c) => c.id === "ch_sync")).toBe(false);
      expect(channels.some((c) => c.id === "ch_eng")).toBe(true);

      expect(await transport.listMessages("ws_taut_hq", "ch_backend")).toEqual([]);
      expect(await transport.listMessages("ws_taut_hq", "ch_sync")).toEqual([]);
      expect(await transport.searchMessages("ws_taut_hq", "sync-descendant")).toEqual([]);

      const deleteEvt = events.find((e) => e.event.type === "channel_deleted");
      expect(deleteEvt?.event).toEqual({
        type: "channel_deleted",
        channel_id: "ch_backend",
        strategy: "cascade",
        affected_channel_ids: ["ch_backend", "ch_sync"],
      });
    });

    it("reparent deletes a channel while preserving and re-anchoring descendants", async () => {
      const transport = new MockTransport();
      const events: SyncEnvelope[] = [];
      transport.subscribe((env) => events.push(env));

      await transport.sendMessage({
        workspace_id: "ws_taut_hq",
        channel_id: "ch_backend",
        blocks: [{ type: "markdown", text: "removed parent message" }],
      });
      await transport.sendMessage({
        workspace_id: "ws_taut_hq",
        channel_id: "ch_sync",
        blocks: [{ type: "markdown", text: "preserved child message" }],
      });

      // Delete ch_backend (parent: ch_eng) -> ch_sync should reparent under ch_eng
      await transport.deleteChannel("ws_taut_hq", "ch_backend", "reparent_to_parent");

      let channels = await transport.listChannels("ws_taut_hq");
      expect(channels.some((c) => c.id === "ch_backend")).toBe(false);

      const reparented = channels.find((c) => c.id === "ch_sync");
      expect(reparented).toBeDefined();
      expect(reparented?.parent_id).toBe("ch_eng");
      expect(reparented?.path).toBe("engineering.sync");

      expect(await transport.listMessages("ws_taut_hq", "ch_backend")).toEqual([]);
      const preserved = await transport.listMessages("ws_taut_hq", "ch_sync");
      expect(preserved).toHaveLength(1);
      expect(preserved[0]?.blocks[0]).toEqual({
        type: "markdown",
        text: "preserved child message",
      });

      const deleteEvt = events.find((e) => e.event.type === "channel_deleted");
      expect(deleteEvt?.event).toEqual({
        type: "channel_deleted",
        channel_id: "ch_backend",
        strategy: "reparent_to_parent",
        affected_channel_ids: ["ch_backend", "ch_sync"],
      });

      // Also verify reparenting when deleting a root channel promotes children to root
      await transport.deleteChannel("ws_taut_hq", "ch_eng", "reparent_to_parent");
      channels = await transport.listChannels("ws_taut_hq");
      expect(channels.some((c) => c.id === "ch_eng")).toBe(false);
      const promotedSync = channels.find((c) => c.id === "ch_sync");
      expect(promotedSync?.parent_id).toBeNull();
      expect(promotedSync?.path).toBe("sync");
    });
  });

  describe("messages: send, unlimited edit, hard delete, thread replies", () => {
    it("sends, repeatedly edits without restriction, and hard-deletes messages", async () => {
      const transport = new MockTransport();

      const sent = await transport.sendMessage({
        workspace_id: "ws_taut_hq",
        channel_id: "ch_general",
        client_nonce: "nonce-123",
        blocks: [{ type: "markdown", text: "Initial draft text" }],
      });

      expect(sent.client_nonce).toBe("nonce-123");
      expect(sent.edited_at).toBeNull();
      expect(sent.author_id).toBe("u_kamal");

      const edit1 = await transport.editMessage("ws_taut_hq", sent.id, [
        { type: "markdown", text: "First revision" },
      ]);
      expect(edit1.edited_at).not.toBeNull();
      expect(edit1.blocks).toEqual([{ type: "markdown", text: "First revision" }]);

      const edit2 = await transport.editMessage("ws_taut_hq", sent.id, [
        { type: "markdown", text: "Second unlimited revision" },
      ]);
      expect(edit2.edited_at).not.toBeNull();
      expect(edit2.blocks).toEqual([
        { type: "markdown", text: "Second unlimited revision" },
      ]);

      const beforeDelete = await transport.listMessages("ws_taut_hq", "ch_general");
      expect(beforeDelete.some((m) => m.id === sent.id)).toBe(true);

      await transport.deleteMessage("ws_taut_hq", sent.id);

      const afterDelete = await transport.listMessages("ws_taut_hq", "ch_general");
      expect(afterDelete.some((m) => m.id === sent.id)).toBe(false);
      expect(
        await transport.searchMessages("ws_taut_hq", "Second unlimited revision"),
      ).toEqual([]);

      await expect(
        transport.editMessage("ws_taut_hq", sent.id, [{ type: "markdown", text: "nope" }]),
      ).rejects.toThrow(`Message ${sent.id} not found`);
    });

    it("manages thread replies and keeps root reply_count synchronized", async () => {
      const transport = new MockTransport();

      const rootListBefore = await transport.listMessages("ws_taut_hq", "ch_eng");
      const rootBefore = rootListBefore.find((m) => m.id === "msg_1");
      expect(rootBefore?.reply_count).toBe(2);

      const seededReplies = await transport.listMessages(
        "ws_taut_hq",
        "ch_eng",
        "msg_1",
      );
      expect(seededReplies).toHaveLength(2);
      expect(seededReplies.every((m) => m.thread_root_id === "msg_1")).toBe(true);

      const newReply = await transport.sendMessage({
        workspace_id: "ws_taut_hq",
        channel_id: "ch_eng",
        thread_root_id: "msg_1",
        blocks: [{ type: "markdown", text: "Third thread reply" }],
      });

      const repliesAfterAdd = await transport.listMessages(
        "ws_taut_hq",
        "ch_eng",
        "msg_1",
      );
      expect(repliesAfterAdd).toHaveLength(3);
      expect(repliesAfterAdd.some((m) => m.id === newReply.id)).toBe(true);

      // Root message list still excludes replies and reflects incremented reply_count
      const rootListAfterAdd = await transport.listMessages("ws_taut_hq", "ch_eng");
      expect(rootListAfterAdd.some((m) => m.id === newReply.id)).toBe(false);
      expect(rootListAfterAdd.find((m) => m.id === "msg_1")?.reply_count).toBe(3);

      // Deleting the reply decrements root reply_count
      await transport.deleteMessage("ws_taut_hq", newReply.id);
      const repliesAfterDelete = await transport.listMessages(
        "ws_taut_hq",
        "ch_eng",
        "msg_1",
      );
      expect(repliesAfterDelete).toHaveLength(2);
      const rootListAfterDelete = await transport.listMessages("ws_taut_hq", "ch_eng");
      expect(rootListAfterDelete.find((m) => m.id === "msg_1")?.reply_count).toBe(2);
    });
  });

  describe("reactions", () => {
    it("adds, toggles off, and cleans up empty reaction entries", async () => {
      const transport = new MockTransport();

      // Add a new emoji reaction to msg_3
      const added = await transport.toggleReaction("ws_taut_hq", "msg_3", "🔥");
      expect(added.reactions).toEqual([
        { emoji: "🔥", count: 1, principal_ids: ["u_kamal"] },
      ]);

      // Toggle off removes the reaction completely when count reaches 0
      const removed = await transport.toggleReaction("ws_taut_hq", "msg_3", "🔥");
      expect(removed.reactions).toEqual([]);

      // Toggle off shared seeded reaction on msg_1 retains other principal
      const decremented = await transport.toggleReaction("ws_taut_hq", "msg_1", "⚡");
      expect(decremented.reactions).toEqual([
        { emoji: "⚡", count: 1, principal_ids: ["u_maya"] },
      ]);

      // Toggle back on restores count to 2
      const restored = await transport.toggleReaction("ws_taut_hq", "msg_1", "⚡");
      expect(restored.reactions).toEqual([
        { emoji: "⚡", count: 2, principal_ids: ["u_maya", "u_kamal"] },
      ]);
    });
  });

  describe("search", () => {
    it("searches across rich blocks, scopes by channel, and handles empty queries", async () => {
      const transport = new MockTransport();

      expect(await transport.searchMessages("ws_taut_hq", "   ")).toEqual([]);

      const ftsHits = await transport.searchMessages("ws_taut_hq", "FTS5");
      expect(ftsHits.length).toBeGreaterThanOrEqual(2);
      expect(ftsHits[0]?.channel_name).toBe("engineering");
      expect(ftsHits[0]?.channel_path).toBe("engineering");
      expect(ftsHits[0]?.snippet.toLowerCase()).toContain("fts5");

      // Matches inside code_diff / approval_card blocks
      const sqlHits = await transport.searchMessages("ws_taut_hq", "idx_channels_path_gist");
      expect(sqlHits).toHaveLength(1);
      expect(sqlHits[0]?.message.id).toBe("msg_2");

      // Scoped to a specific channel
      const generalOnly = await transport.searchMessages(
        "ws_taut_hq",
        "FTS5",
        "ch_general",
      );
      expect(generalOnly).toEqual([]);

      const generalWelcome = await transport.searchMessages(
        "ws_taut_hq",
        "self-hostable",
        "ch_general",
      );
      expect(generalWelcome).toHaveLength(1);
      expect(generalWelcome[0]?.message.id).toBe("msg_6");
    });
  });

  describe("approvals & agent runs", () => {
    it("decides pending approval cards (approve and deny) and returns null for unknown IDs", async () => {
      const transport = new MockTransport();

      const approvedMsg = await transport.decideApproval({
        workspace_id: "ws_taut_hq",
        run_id: "run_seed_1",
        approval_id: "appr_seed_1",
        approved: true,
        comment: "Looks good",
      });

      expect(approvedMsg).not.toBeNull();
      const approvedCard = approvedMsg?.blocks.find(
        (b) => b.type === "approval_card" && b.approval_id === "appr_seed_1",
      );
      expect(approvedCard).toMatchObject({
        type: "approval_card",
        status: "approved",
        decided_by: "u_kamal",
      });
      expect(
        approvedCard?.type === "approval_card" ? approvedCard.decided_at : null,
      ).not.toBeNull();

      // Test denying on a fresh instance
      const freshTransport = new MockTransport();
      const deniedMsg = await freshTransport.decideApproval({
        workspace_id: "ws_taut_hq",
        run_id: "run_seed_1",
        approval_id: "appr_seed_1",
        approved: false,
      });
      const deniedCard = deniedMsg?.blocks.find(
        (b) => b.type === "approval_card" && b.approval_id === "appr_seed_1",
      );
      expect(deniedCard).toMatchObject({
        type: "approval_card",
        status: "denied",
        decided_by: "u_kamal",
      });

      const missing = await transport.decideApproval({
        workspace_id: "ws_taut_hq",
        run_id: "run_missing",
        approval_id: "appr_missing",
        approved: true,
      });
      expect(missing).toBeNull();
    });

    it("starts an agent run and posts an agent response message", async () => {
      const transport = new MockTransport();

      const run = await transport.startAgentRun({
        workspace_id: "ws_taut_hq",
        agent_id: "a_codex",
        channel_id: "ch_agents",
        prompt: "Summarize recent sync benchmarks",
      });

      expect(run.status).toBe("completed");
      expect(run.agent_id).toBe("a_codex");

      const messages = await transport.listMessages("ws_taut_hq", "ch_agents");
      expect(messages).toHaveLength(1);
      expect(messages[0]?.author_id).toBe("a_codex");
      expect(messages[0]?.blocks.some((b) => b.type === "agent_tool_call")).toBe(true);
    });
  });

  describe("UI profile persistence", () => {
    it("reads and persists theme, tokens, custom CSS, pane widths, and layout tree", async () => {
      const transport = new MockTransport();

      const initial = await transport.getUiProfile("ws_taut_hq");
      expect(initial.theme_name).toBe("taut-dark");
      expect(initial.sidebar_width).toBe(264);

      const layoutTree: LayoutNode = {
        type: "split",
        direction: "horizontal",
        ratio: 0.25,
        first: { type: "pane", id: "sidebar", kind: "channels" },
        second: { type: "pane", id: "main", kind: "messages" },
      };

      const saved = await transport.saveUiProfile({
        workspace_id: "ws_taut_hq",
        theme_name: "midnight-indigo",
        theme_tokens: { "--taut-accent": "#818cf8", "--taut-bg": "#0b0d14" },
        custom_css: ".message-row { letter-spacing: 0.01em; }",
        sidebar_width: 300,
        thread_width: 440,
        layout_tree: layoutTree,
      });

      expect(saved.theme_name).toBe("midnight-indigo");
      expect(saved.sidebar_width).toBe(300);
      expect(saved.thread_width).toBe(440);
      expect(saved.layout_tree).toEqual(layoutTree);

      const reloaded = await transport.getUiProfile("ws_taut_hq");
      expect(reloaded).toEqual(saved);

      const snapshot = await transport.getWorkspaceSnapshot("ws_taut_hq");
      expect(snapshot.ui_profile).toEqual(saved);
    });
  });

  describe("subscribe() event delivery", () => {
    it("delivers ordered sync envelopes to active listeners and stops after unsubscribe", async () => {
      const transport = new MockTransport();
      const receivedA: SyncEnvelope[] = [];
      const receivedB = vi.fn<(env: SyncEnvelope) => void>();

      const unsubA = transport.subscribe((env) => receivedA.push(env));
      const unsubB = transport.subscribe(receivedB);

      const ch = await transport.createChannel({
        workspace_id: "ws_taut_hq",
        name: "events-test",
      });
      const msg = await transport.sendMessage({
        workspace_id: "ws_taut_hq",
        channel_id: ch.id,
        blocks: [{ type: "markdown", text: "hello stream" }],
      });
      await transport.editMessage("ws_taut_hq", msg.id, [
        { type: "markdown", text: "edited stream" },
      ]);
      await transport.toggleReaction("ws_taut_hq", msg.id, "🎉");
      await transport.saveUiProfile({
        workspace_id: "ws_taut_hq",
        theme_name: "taut-dark",
        theme_tokens: {},
        custom_css: "",
        sidebar_width: 280,
        thread_width: 390,
        layout_tree: null,
      });
      await transport.deleteMessage("ws_taut_hq", msg.id);

      expect(receivedA.map((e) => e.event.type)).toEqual([
        "channel_created",
        "message_created",
        "message_updated",
        "reaction_updated",
        "ui_profile_updated",
        "message_deleted",
      ]);
      expect(receivedB).toHaveBeenCalledTimes(6);

      // Verify monotonically increasing seq and workspace tagging
      for (let i = 1; i < receivedA.length; i += 1) {
        expect(receivedA[i]!.seq).toBeGreaterThan(receivedA[i - 1]!.seq);
        expect(receivedA[i]!.workspace_id).toBe("ws_taut_hq");
      }

      // Unsubscribe A and confirm only B receives subsequent events
      unsubA();
      await transport.sendMessage({
        workspace_id: "ws_taut_hq",
        channel_id: ch.id,
        blocks: [{ type: "markdown", text: "after unsub A" }],
      });

      expect(receivedA).toHaveLength(6);
      expect(receivedB).toHaveBeenCalledTimes(7);

      unsubB();
      await transport.sendMessage({
        workspace_id: "ws_taut_hq",
        channel_id: ch.id,
        blocks: [{ type: "markdown", text: "after unsub B" }],
      });
      expect(receivedB).toHaveBeenCalledTimes(7);
    });
  });
});
