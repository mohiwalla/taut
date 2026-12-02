use uuid::Uuid;

pub type WorkspaceId = String;
pub type PrincipalId = String;
pub type ChannelId = String;
pub type MessageId = String;
pub type AttachmentId = String;
pub type AgentRunId = String;
pub type WidgetId = String;
pub type CanvasId = String;
pub type RevisionId = String;

/// Generates a time-ordered UUIDv7 identifier string.
pub fn new_id() -> String {
    Uuid::now_v7().to_string()
}

/// Validates and normalizes a channel slug to an `ltree`-safe label (`[a-z0-9_]+`).
pub fn sanitize_ltree_label(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() || lower == '_' {
            out.push(lower);
        } else if lower == '-' || lower == ' ' || lower == '/' {
            if !out.ends_with('_') {
                out.push('_');
            }
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "channel".to_string()
    } else {
        trimmed
    }
}

/// Builds a Postgres `ltree` path from an optional parent path and a channel slug.
pub fn build_channel_path(parent_path: Option<&str>, slug: &str) -> String {
    let label = sanitize_ltree_label(slug);
    match parent_path {
        Some(p) if !p.is_empty() => format!("{p}.{label}"),
        _ => label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_nested_ltree_paths() {
        assert_eq!(build_channel_path(None, "Engineering"), "engineering");
        assert_eq!(
            build_channel_path(Some("engineering"), "backend-sync"),
            "engineering.backend_sync"
        );
        assert_eq!(
            build_channel_path(Some("engineering.backend_sync"), "SQLite FTS5"),
            "engineering.backend_sync.sqlite_fts5"
        );
    }
}
