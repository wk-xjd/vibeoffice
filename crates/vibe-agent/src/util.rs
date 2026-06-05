//! Small shared helpers.

/// Truncate by Unicode scalar count (safe for CJK), appending "..." when trimmed.
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max_chars).collect::<String>())
    }
}

/// First `max_chars` of an ASCII-safe id prefix (UUID hex); falls back to char truncate.
pub fn id_prefix(id: &str, max_chars: usize) -> String {
    if id.is_ascii() && id.len() <= max_chars {
        id.to_string()
    } else if id.is_ascii() {
        id[..max_chars.min(id.len())].to_string()
    } else {
        truncate_chars(id, max_chars)
    }
}
