-- Taut initial PostgreSQL schema
CREATE EXTENSION IF NOT EXISTS ltree;

CREATE TABLE IF NOT EXISTS workspaces (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    server_url TEXT NOT NULL,
    edit_history_visible BOOLEAN NOT NULL DEFAULT TRUE,
    compliance_mode BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS principals (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('human', 'agent')),
    handle TEXT NOT NULL,
    display_name TEXT NOT NULL,
    avatar_url TEXT,
    status TEXT NOT NULL DEFAULT 'online',
    status_text TEXT,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (workspace_id, handle)
);
CREATE INDEX IF NOT EXISTS idx_principals_workspace ON principals (workspace_id);

CREATE TABLE IF NOT EXISTS human_accounts (
    id TEXT PRIMARY KEY,
    principal_id TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    email TEXT NOT NULL UNIQUE,
    password_hash TEXT,
    oidc_provider TEXT,
    oidc_subject TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (oidc_provider, oidc_subject)
);
CREATE INDEX IF NOT EXISTS idx_human_accounts_principal ON human_accounts (principal_id);

CREATE TABLE IF NOT EXISTS sessions (
    token TEXT PRIMARY KEY,
    principal_id TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS idx_sessions_principal ON sessions (principal_id);

CREATE TABLE IF NOT EXISTS magic_link_tokens (
    token TEXT PRIMARY KEY,
    email TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    consumed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS agent_configs (
    principal_id TEXT PRIMARY KEY REFERENCES principals(id) ON DELETE CASCADE,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    owner_principal_id TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    execution_mode TEXT NOT NULL,
    harness TEXT NOT NULL,
    model TEXT,
    capabilities JSONB NOT NULL DEFAULT '[]'::jsonb,
    endpoint_url TEXT,
    command TEXT
);
CREATE INDEX IF NOT EXISTS idx_agent_configs_workspace ON agent_configs (workspace_id);

CREATE TABLE IF NOT EXISTS channels (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    parent_id TEXT REFERENCES channels(id) ON DELETE SET NULL,
    path ltree NOT NULL,
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    topic TEXT,
    is_private BOOLEAN NOT NULL DEFAULT FALSE,
    inherit_parent_acl BOOLEAN NOT NULL DEFAULT TRUE,
    is_dm BOOLEAN NOT NULL DEFAULT FALSE,
    archived_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (workspace_id, path)
);
CREATE INDEX IF NOT EXISTS idx_channels_path_gist ON channels USING GIST (path);
CREATE INDEX IF NOT EXISTS idx_channels_workspace_parent ON channels (workspace_id, parent_id);

CREATE TABLE IF NOT EXISTS channel_members (
    channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    principal_id TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    role TEXT NOT NULL DEFAULT 'member',
    joined_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (channel_id, principal_id)
);

CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    thread_root_id TEXT REFERENCES messages(id) ON DELETE CASCADE,
    author_id TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    seq BIGINT NOT NULL,
    client_nonce TEXT,
    blocks JSONB NOT NULL,
    plain_text TEXT NOT NULL DEFAULT '',
    reply_count INT NOT NULL DEFAULT 0,
    latest_reply_at TIMESTAMPTZ,
    edited_at TIMESTAMPTZ,
    deleted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS idx_messages_channel_seq ON messages (channel_id, seq);
CREATE INDEX IF NOT EXISTS idx_messages_workspace_seq ON messages (workspace_id, seq);
CREATE INDEX IF NOT EXISTS idx_messages_thread_seq ON messages (thread_root_id, seq) WHERE thread_root_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_messages_plain_text_fts ON messages USING GIN (to_tsvector('english', plain_text));

CREATE TABLE IF NOT EXISTS message_revisions (
    id TEXT PRIMARY KEY,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    blocks JSONB NOT NULL,
    edited_by TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    edited_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS idx_message_revisions_message ON message_revisions (message_id, edited_at);

CREATE TABLE IF NOT EXISTS reactions (
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    principal_id TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    emoji TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (message_id, principal_id, emoji)
);
CREATE INDEX IF NOT EXISTS idx_reactions_message ON reactions (message_id);

CREATE TABLE IF NOT EXISTS attachments (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    uploaded_by TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    filename TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes BIGINT NOT NULL,
    storage_key TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    url TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS idx_attachments_workspace ON attachments (workspace_id, channel_id);

CREATE TABLE IF NOT EXISTS agent_runs (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    agent_id TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    thread_root_id TEXT REFERENCES messages(id) ON DELETE SET NULL,
    triggered_by TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    execution_mode TEXT NOT NULL,
    harness TEXT NOT NULL,
    status TEXT NOT NULL,
    harness_session_ref TEXT,
    prompt TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS idx_agent_runs_workspace ON agent_runs (workspace_id, channel_id);

CREATE TABLE IF NOT EXISTS agent_run_events (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES agent_runs(id) ON DELETE CASCADE,
    seq BIGINT NOT NULL,
    kind TEXT NOT NULL,
    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS idx_agent_run_events_run ON agent_run_events (run_id, seq);

CREATE TABLE IF NOT EXISTS sync_events (
    seq BIGSERIAL PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    event JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS idx_sync_events_workspace_seq ON sync_events (workspace_id, seq);

CREATE TABLE IF NOT EXISTS ui_profiles (
    principal_id TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    theme_name TEXT NOT NULL DEFAULT 'taut-dark',
    theme_tokens JSONB NOT NULL DEFAULT '{}'::jsonb,
    custom_css TEXT NOT NULL DEFAULT '',
    sidebar_width INT NOT NULL DEFAULT 264,
    thread_width INT NOT NULL DEFAULT 380,
    layout_tree JSONB,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (principal_id, workspace_id)
);

CREATE TABLE IF NOT EXISTS ui_widgets (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    owner_id TEXT NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    source_bundle TEXT NOT NULL,
    permissions JSONB NOT NULL DEFAULT '[]'::jsonb,
    shared_scope TEXT NOT NULL DEFAULT 'personal',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS idx_ui_widgets_workspace ON ui_widgets (workspace_id);
