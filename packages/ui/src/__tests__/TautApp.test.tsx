import { MockTransport } from "@taut/transport";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TautApp } from "../TautApp";

afterEach(() => {
  cleanup();
});

async function renderApp() {
  const transport = new MockTransport();
  const user = userEvent.setup();
  const utils = render(<TautApp transport={transport} />);
  await screen.findByText("Taut Engineering");
  await screen.findByText(/Local FTS5 search over 10,000 messages/i);
  return { transport, user, ...utils };
}

describe("TautApp — Slack-familiar 3-pane shell & @ui-sdk a11y", () => {
  it("renders the 3-pane Slack shell, nested channel tree with ARIA roles, and DM/agent badges", async () => {
    await renderApp();

    // Slack terminology
    expect(screen.getByRole("navigation", { name: "Workspaces" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Threads" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Activity" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Later" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Drafts & Sent" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Canvases" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Huddles" })).toBeInTheDocument();

    // Nested channel tree with proper ARIA roles
    const tree = screen.getByRole("tree", { name: "Channels" });
    expect(tree).toBeInTheDocument();
    const treeItems = within(tree).getAllByRole("treeitem");
    expect(treeItems.length).toBeGreaterThanOrEqual(6);
    expect(within(tree).getByText("engineering")).toBeInTheDocument();
    expect(within(tree).getByText("backend")).toBeInTheDocument();
    expect(within(tree).getByText("sync")).toBeInTheDocument();
    expect(within(tree).getByText("security")).toBeInTheDocument();

    // Agent principals badges
    expect(screen.getAllByText(/AGENT · (ACP\/MCP|MCP)/i).length).toBeGreaterThanOrEqual(2);

    // Main composer textbox
    expect(screen.getByRole("textbox", { name: /Message #engineering/i })).toBeInTheDocument();
  });

  it("navigates nested channel tree, shows full breadcrumb, creates subchannel, and supports reparent vs cascade delete", async () => {
    const { user } = await renderApp();

    // Select deeply nested #sync channel
    const tree = screen.getByRole("tree", { name: "Channels" });
    await user.click(within(tree).getByText("sync"));

    const breadcrumb = screen.getByRole("heading", { name: "Channel path" });
    expect(breadcrumb).toHaveTextContent("#engineering");
    expect(breadcrumb).toHaveTextContent("#backend");
    expect(breadcrumb).toHaveTextContent("#sync");

    // Create a nested subchannel under #backend
    await user.click(
      screen.getByRole("button", { name: "Create subchannel under backend" }),
    );
    const createDialog = await screen.findByRole("dialog");
    expect(within(createDialog).getByText("Create Subchannel")).toBeInTheDocument();
    await user.type(
      within(createDialog).getByRole("textbox", { name: "Channel name" }),
      "migrations",
    );
    await user.click(
      within(createDialog).getByRole("button", { name: "Create Channel" }),
    );

    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "Channel path" })).toHaveTextContent(
        "#migrations",
      );
    });
    expect(screen.getByRole("heading", { name: "Channel path" })).toHaveTextContent(
      "#backend",
    );

    // Delete #backend with Reparent strategy -> #sync and #migrations survive under #engineering
    await user.click(
      screen.getByRole("button", { name: "Delete channel backend" }),
    );
    const deleteDialog = await screen.findByRole("dialog");
    expect(
      within(deleteDialog).getByText(/Reparent subchannels to parent/i),
    ).toBeInTheDocument();
    expect(
      within(deleteDialog).getByText(/Cascade delete subchannels/i),
    ).toBeInTheDocument();

    await user.click(
      within(deleteDialog).getByRole("button", { name: "Confirm Delete" }),
    );

    await waitFor(() => {
      const updatedTree = screen.getByRole("tree", { name: "Channels" });
      expect(within(updatedTree).queryByText("backend")).not.toBeInTheDocument();
      expect(within(updatedTree).getByText("sync")).toBeInTheDocument();
      expect(within(updatedTree).getByText("migrations")).toBeInTheDocument();
    });

    // Now delete #engineering with Cascade strategy -> nested #sync and #migrations are also removed
    await user.click(
      screen.getByRole("button", { name: "Delete channel engineering" }),
    );
    const cascadeDialog = await screen.findByRole("dialog");
    await user.click(
      within(cascadeDialog).getByText(/Cascade delete subchannels/i),
    );
    await user.click(
      within(cascadeDialog).getByRole("button", { name: "Confirm Delete" }),
    );

    await waitFor(() => {
      const updatedTree = screen.getByRole("tree", { name: "Channels" });
      expect(within(updatedTree).queryByText("engineering")).not.toBeInTheDocument();
      expect(within(updatedTree).queryByText("sync")).not.toBeInTheDocument();
      expect(within(updatedTree).queryByText("migrations")).not.toBeInTheDocument();
    });
  });

  it("sends a message, inline-edits via Up arrow in empty composer, toggles reaction, and deletes message", async () => {
    const { user } = await renderApp();

    const composer = screen.getByRole("textbox", {
      name: /Message #engineering/i,
    });
    await user.type(composer, "Shipping Rust FTS5 engine{Enter}");

    expect(await screen.findByText("Shipping Rust FTS5 engine")).toBeInTheDocument();

    // Press ArrowUp in empty composer to enter inline edit for the last message
    await user.click(composer);
    await user.keyboard("{ArrowUp}");

    const editBox = await screen.findByRole("textbox", {
      name: "Edit message",
    });
    expect(editBox).toHaveValue("Shipping Rust FTS5 engine");

    await user.clear(editBox);
    await user.type(editBox, "Shipping Rust FTS5 engine v2{Enter}");

    expect(
      await screen.findByText("Shipping Rust FTS5 engine v2"),
    ).toBeInTheDocument();
    expect(screen.getByText("(edited)")).toBeInTheDocument();

    // Toggle quick reaction on our message
    const row = screen
      .getByText("Shipping Rust FTS5 engine v2")
      .closest("article")!;
    await user.click(within(row).getByRole("button", { name: "React 👍" }));
    const reactionsGroup = within(row).getByRole("group", {
      name: "Reactions",
    });
    expect(
      within(reactionsGroup).getByRole("button", { name: /👍/ }),
    ).toBeInTheDocument();

    // Delete our message
    await user.click(within(row).getByRole("button", { name: "Delete message" }));
    await waitFor(() => {
      expect(
        screen.queryByText("Shipping Rust FTS5 engine v2"),
      ).not.toBeInTheDocument();
    });
  });

  it("opens the thread drawer and posts a reply", async () => {
    const { user } = await renderApp();

    await user.click(screen.getByRole("button", { name: /2 replies/i }));

    const drawer = await screen.findByRole("complementary", {
      name: "Thread drawer",
    });
    expect(
      within(drawer).getByText(/Does hard delete also purge the FTS5 index/i),
    ).toBeInTheDocument();

    const threadComposer = within(drawer).getByRole("textbox", {
      name: "Reply in thread",
    });
    await user.type(threadComposer, "Verified atomic SQLite purge!{Enter}");

    expect(
      await within(drawer).findByText("Verified atomic SQLite purge!"),
    ).toBeInTheDocument();
  });

  it("supports Cmd/Ctrl+K Quick Switcher and Cmd/Ctrl+G Local FTS5 Search", async () => {
    const { user } = await renderApp();
    const isMac =
      typeof navigator !== "undefined" &&
      /Mac|iPod|iPhone|iPad/i.test(navigator.platform || navigator.userAgent);
    const mod = isMac ? { metaKey: true } : { ctrlKey: true };

    // Open Quick Switcher with Cmd/Ctrl+K
    fireEvent.keyDown(document, { key: "k", ...mod });
    const quickDialog = await screen.findByRole("dialog");
    const cmdInput = within(quickDialog).getByRole("combobox", {
      name: "Jump to channel or command",
    });
    await user.type(cmdInput, "general");
    await user.click(within(quickDialog).getByText("general"));

    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "Channel path" })).toHaveTextContent(
        "#general",
      );
    });

    // Open Local FTS5 Search with Cmd/Ctrl+G
    fireEvent.keyDown(document, { key: "g", ...mod });
    const searchDialog = await screen.findByRole("dialog");
    const searchInput = within(searchDialog).getByRole("textbox", {
      name: "Search messages",
    });
    await user.type(searchInput, "FTS5");

    expect(
      await within(searchDialog).findByText(/4\.2 ms p99/i),
    ).toBeInTheDocument();
  });

  it("supports keyboard navigation in the nested channel tree and Alt+Down channel switching", async () => {
    const { user } = await renderApp();

    const tree = screen.getByRole("tree", { name: "Channels" });
    const engItem = within(tree).getByRole("treeitem", { name: /engineering/i });
    engItem.focus();
    expect(document.activeElement).toBe(engItem);

    // Move down with ArrowDown inside the @ui-sdk Tree
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).not.toBe(engItem);
    expect(document.activeElement?.getAttribute("role")).toBe("treeitem");

    // Alt+ArrowDown switches active channel
    fireEvent.keyDown(document, { key: "ArrowDown", altKey: true });
    await waitFor(() => {
      expect(
        screen.getByRole("heading", { name: "Channel path" }).textContent,
      ).not.toBe("#engineering");
    });
  });

  it("approves an agent ApprovalCard via transport.decideApproval", async () => {
    const { transport, user } = await renderApp();
    const spy = vi.spyOn(transport, "decideApproval");

    expect(
      screen.getByText("Apply migration & restart local taut-server"),
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Approve" }));

    expect(spy).toHaveBeenCalledWith(
      expect.objectContaining({
        run_id: "run_seed_1",
        approval_id: "appr_seed_1",
        approved: true,
      }),
    );

    expect(await screen.findByText(/Approved by Kamal/i)).toBeInTheDocument();
  });

  it("updates live CSS tokens in the UI Customizer and saves via transport.saveUiProfile", async () => {
    const { transport, user, container } = await renderApp();
    const saveSpy = vi.spyOn(transport, "saveUiProfile");

    await user.click(screen.getByRole("button", { name: "Open UI Customizer" }));

    const customizer = await screen.findByRole("complementary", {
      name: "Live UI Customizer",
    });

    const accentInput = within(customizer).getByRole("textbox", {
      name: "Accent Color (--taut-accent)",
    });
    await user.clear(accentInput);
    await user.type(accentInput, "#e11d48");

    const appRoot = container.querySelector(".taut-app") as HTMLElement;
    expect(appRoot.style.getPropertyValue("--taut-accent")).toBe("#e11d48");

    const cssEditor = within(customizer).getByRole("textbox", {
      name: "Custom CSS",
    });
    await user.click(cssEditor);
    await user.paste(".taut-custom-marker { color: red; }");
    expect(
      container.querySelector('style[data-taut-custom-css="true"]')?.textContent,
    ).toContain(".taut-custom-marker");

    await user.click(
      within(customizer).getByRole("button", { name: "Save Profile" }),
    );
    expect(saveSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        theme_tokens: expect.objectContaining({ "--taut-accent": "#e11d48" }),
      }),
    );
  });

  it("shows Continue with Google and Continue with Microsoft SSO buttons in Connect Server dialog", async () => {
    const { user } = await renderApp();

    await user.click(
      screen.getByRole("button", { name: "Connect or add server" }),
    );

    const dialog = await screen.findByRole("dialog");
    const googleBtn = within(dialog).getByRole("button", {
      name: /Continue with Google/i,
    });
    const msBtn = within(dialog).getByRole("button", {
      name: /Continue with Microsoft/i,
    });

    expect(googleBtn).toHaveAttribute(
      "data-sso-url",
      "http://localhost:3030/api/v1/auth/oidc/google/start",
    );
    expect(msBtn).toHaveAttribute(
      "data-sso-url",
      "http://localhost:3030/api/v1/auth/oidc/microsoft/start",
    );

    await user.click(googleBtn);
    expect(
      within(dialog).getByRole("status"),
    ).toHaveTextContent(
      "http://localhost:3030/api/v1/auth/oidc/google/start",
    );

    await user.click(msBtn);
    expect(
      within(dialog).getByRole("status"),
    ).toHaveTextContent(
      "http://localhost:3030/api/v1/auth/oidc/microsoft/start",
    );
  });

  it("exposes safe agent UI actions with undo/redo via useTautUiAgent", async () => {
    const { container } = await renderApp();

    const agent = window.__tautUiAgent;
    expect(agent).toBeDefined();

    // Agent changes theme token
    act(() => {
      agent!.actions.setThemeToken("--taut-accent", "#14b8a6");
    });
    await waitFor(() => {
      const appRoot = container.querySelector(".taut-app") as HTMLElement;
      expect(appRoot.style.getPropertyValue("--taut-accent")).toBe("#14b8a6");
    });

    // Undo restores previous accent color
    await act(async () => {
      await agent!.undo();
    });
    await waitFor(() => {
      const appRoot = container.querySelector(".taut-app") as HTMLElement;
      expect(appRoot.style.getPropertyValue("--taut-accent")).toBe("#1d9bd1");
    });
  });

  it("invokes transport.startAgentRun when mentioning @codex in the composer", async () => {
    const { transport, user } = await renderApp();
    const runSpy = vi.spyOn(transport, "startAgentRun");

    const composer = screen.getByRole("textbox", {
      name: /Message #engineering/i,
    });
    await user.type(composer, "@codex check sync benchmarks{Enter}");

    expect(runSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        agent_id: "a_codex",
        prompt: "check sync benchmarks",
      }),
    );
    expect(
      await screen.findByText(/Completed local run for:/i),
    ).toBeInTheDocument();
  });

  it("opens searchable Emoji Picker popover instead of hardcoding a single reaction", async () => {
    const { user } = await renderApp();

    const row = screen
      .getByText(/Local FTS5 search over 10,000 messages/i)
      .closest("article")!;
    await user.click(within(row).getByRole("button", { name: "Add reaction" }));

    const emojiSearch = await screen.findByRole("textbox", {
      name: "Search emojis",
    });
    await user.type(emojiSearch, "party");
    await user.click(await screen.findByRole("gridcell", { name: "tada" }));

    const reactionsGroup = within(row).getByRole("group", {
      name: "Reactions",
    });
    expect(
      within(reactionsGroup).getByRole("button", { name: /🎉/ }),
    ).toBeInTheDocument();
  });

  it("supports keyboard selection in composer @mention popup, workspace popover switching, and shortcut remapping", async () => {
    const { user } = await renderApp();

    // Typing @cod and pressing Enter picks @codex instead of sending raw text
    const composer = screen.getByRole("textbox", {
      name: /Message #engineering/i,
    });
    await user.type(composer, "@cod{Enter}");
    expect(composer).toHaveValue("@codex ");

    // Workspace Switcher popover replaces stacked rail buttons
    await user.click(
      screen.getByRole("button", { name: /Switch workspace \(Taut Engineering\)/i }),
    );
    await user.click(await screen.findByText("Open Agent Lab"));
    expect(await screen.findByText(/Switched to/i)).toBeInTheDocument();

    // Shortcuts modal supports remapping
    await user.click(screen.getByRole("button", { name: "Keyboard shortcuts" }));
    const dialog = await screen.findByRole("dialog");
    const remapBtn = within(dialog).getByRole("button", {
      name: /Remap Quick Switcher/i,
    });
    await user.click(remapBtn);
    expect(remapBtn).toHaveTextContent("Press keys…");
  });
});
