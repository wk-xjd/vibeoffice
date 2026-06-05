//! Long-term memory for the Agent — persists across sessions.
//!
//! Stores extracted knowledge ("memories") in a local JSON file.
//! Each memory has a category, content, confidence score, and usage count.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tracing::{debug, info, warn};

const MAX_MEMORIES: usize = 200;
const MAX_INJECT_TOKENS: usize = 100;
const RELEVANCE_BOOST: f32 = 2.0;
/// Half-life for time decay (seconds). Memories decay to 50% score after this period.
/// 3 days = 259200s — recent memories surface strongly, week-old ones still contribute.
const DECAY_HALF_LIFE_SECS: f64 = 259_200.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Memory {
    pub id: String,
    pub category: MemoryCategory,
    pub content: String,
    /// 0.0–1.0, higher = more confident
    pub confidence: f32,
    pub created_at: u64,
    pub last_used: u64,
    pub use_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum MemoryCategory {
    /// User preferences (style, format, language)
    Preference,
    /// Learned patterns about tools/commands
    ToolPattern,
    /// Common pitfalls and how to avoid them
    Pitfall,
    /// Frequently used file paths or templates
    Shortcut,
    /// General knowledge extracted from interactions
    Knowledge,
}

impl std::fmt::Display for MemoryCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MemoryCategory::Preference => write!(f, "偏好"),
            MemoryCategory::ToolPattern => write!(f, "工具模式"),
            MemoryCategory::Pitfall => write!(f, "常见错误"),
            MemoryCategory::Shortcut => write!(f, "快捷方式"),
            MemoryCategory::Knowledge => write!(f, "知识"),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MemoryStore {
    pub memories: Vec<Memory>,
    #[serde(skip)]
    file_path: PathBuf,
}

impl MemoryStore {
    /// Open or create a memory store at the given directory.
    pub fn open(dir: &std::path::Path) -> Self {
        let file_path = dir.join("agent_memories.json");
        if file_path.exists() {
            match std::fs::read_to_string(&file_path) {
                Ok(content) => {
                    if let Ok(mut store) = serde_json::from_str::<MemoryStore>(&content) {
                        store.file_path = file_path;
                        info!(count = store.memories.len(), "Loaded memories");
                        return store;
                    }
                }
                Err(e) => warn!("Failed to read memories: {}", e),
            }
        }
        Self {
            memories: Vec::new(),
            file_path,
        }
    }

    /// Persist to disk.
    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            if let Some(parent) = self.file_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = std::fs::write(&self.file_path, json) {
                warn!("Failed to save memories: {}", e);
            }
        }
    }

    /// Add a new memory. Deduplicates by content similarity.
    pub fn add(&mut self, category: MemoryCategory, content: String, confidence: f32) {
        let now = now_epoch();

        // Check for duplicates or similar memories
        if let Some(existing) = self.memories.iter_mut().find(|m| {
            m.category == category && content_similar(&m.content, &content)
        }) {
            existing.confidence = (existing.confidence + confidence) / 2.0;
            existing.last_used = now;
            existing.use_count += 1;
            debug!(id = %existing.id, "Updated existing memory");
            self.save();
            return;
        }

        let memory = Memory {
            id: uuid::Uuid::new_v4().to_string(),
            category,
            content,
            confidence: confidence.clamp(0.0, 1.0),
            created_at: now,
            last_used: now,
            use_count: 1,
        };
        info!(id = %memory.id, cat = %memory.category, "New memory");
        self.memories.push(memory);

        // Evict low-value memories: factor in time decay so stale entries get evicted first
        if self.memories.len() > MAX_MEMORIES {
            let now = now_epoch();
            self.memories.sort_by(|a, b| {
                let score_a = a.confidence * (a.use_count as f32).sqrt() * time_decay(a.last_used, now);
                let score_b = b.confidence * (b.use_count as f32).sqrt() * time_decay(b.last_used, now);
                score_b.partial_cmp(&score_a).unwrap_or(std::cmp::Ordering::Equal)
            });
            self.memories.truncate(MAX_MEMORIES);
        }

        self.save();
    }

    /// Mark a memory as used (bumps last_used and use_count).
    #[allow(dead_code)]
    pub fn touch(&mut self, id: &str) {
        if let Some(m) = self.memories.iter_mut().find(|m| m.id == id) {
            m.last_used = now_epoch();
            m.use_count += 1;
        }
    }

    /// List all memories, optionally filtered by category.
    pub fn list(&self, category: Option<&MemoryCategory>) -> Vec<&Memory> {
        self.memories
            .iter()
            .filter(|m| category.map_or(true, |c| &m.category == c))
            .collect()
    }

    /// Remove a memory by ID. Returns true if found and removed.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.memories.len();
        self.memories.retain(|m| m.id != id);
        let removed = self.memories.len() < before;
        if removed {
            info!(id = id, "Memory removed");
            self.save();
        }
        removed
    }

    /// Remove all memories in a given category (or all if None).
    pub fn clear(&mut self, category: Option<&MemoryCategory>) -> usize {
        let before = self.memories.len();
        match category {
            Some(cat) => self.memories.retain(|m| &m.category != cat),
            None => self.memories.clear(),
        }
        let removed = before - self.memories.len();
        if removed > 0 {
            info!(removed = removed, "Memories cleared");
            self.save();
        }
        removed
    }

    /// Add a user-defined rule (stored as Preference with high confidence).
    pub fn add_rule(&mut self, rule: String) {
        self.add(MemoryCategory::Preference, rule, 0.95);
    }

    /// List all user-created rules (high-confidence Preference memories).
    pub fn list_rules(&self) -> Vec<&Memory> {
        self.memories
            .iter()
            .filter(|m| m.category == MemoryCategory::Preference && m.confidence >= 0.9)
            .collect()
    }

    /// Build a system prompt fragment from high-confidence memories.
    /// Legacy: no topic awareness.
    #[allow(dead_code)]
    pub fn to_system_context(&self) -> Option<String> {
        self.to_system_context_for(None)
    }

    /// Build a system prompt fragment, boosting memories relevant to `current_topic`.
    /// Scoring: base × time_decay + keyword_overlap × RELEVANCE_BOOST
    pub fn to_system_context_for(&self, current_topic: Option<&str>) -> Option<String> {
        let now = now_epoch();
        let mut ranked: Vec<(&Memory, f32)> = self
            .memories
            .iter()
            .filter(|m| m.confidence >= 0.4)
            .map(|m| {
                let base_score = m.confidence * (m.use_count as f32).sqrt();
                let decay = time_decay(m.last_used, now);
                let relevance = current_topic
                    .map(|topic| keyword_overlap(&m.content, topic))
                    .unwrap_or(0.0);
                let final_score = base_score * decay + relevance * RELEVANCE_BOOST;
                (m, final_score)
            })
            .collect();

        if ranked.is_empty() {
            return None;
        }

        ranked.sort_by(|a, b| {
            b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)
        });
        ranked.truncate(MAX_INJECT_TOKENS);

        let mut by_category: HashMap<&MemoryCategory, Vec<(&str, f32)>> = HashMap::new();
        for (m, score) in &ranked {
            by_category
                .entry(&m.category)
                .or_default()
                .push((&m.content, *score));
        }

        let mut lines = Vec::new();
        for (cat, items) in &by_category {
            lines.push(format!("[{}]", cat));
            for (content, _) in items {
                lines.push(format!("- {}", content));
            }
        }

        Some(lines.join("\n"))
    }
}

/// Content similarity: Jaccard overlap on segmented tokens.
fn content_similar(a: &str, b: &str) -> bool {
    let a_norm = a.to_lowercase();
    let b_norm = b.to_lowercase();
    if a_norm == b_norm {
        return true;
    }
    let tokens_a: std::collections::HashSet<&str> = segment_tokens(&a_norm).collect();
    let tokens_b: std::collections::HashSet<&str> = segment_tokens(&b_norm).collect();
    if tokens_a.is_empty() || tokens_b.is_empty() {
        return false;
    }
    let intersection = tokens_a.intersection(&tokens_b).count();
    let union = tokens_a.union(&tokens_b).count();
    let jaccard = intersection as f32 / union as f32;
    jaccard > 0.7
}

/// Bag-of-words keyword overlap score (0.0–1.0).
fn keyword_overlap(memory_content: &str, topic: &str) -> f32 {
    let mem_lower = memory_content.to_lowercase();
    let topic_lower = topic.to_lowercase();
    let mem_tokens: std::collections::HashSet<&str> = segment_tokens(&mem_lower).collect();
    let topic_tokens: std::collections::HashSet<&str> = segment_tokens(&topic_lower).collect();
    if topic_tokens.is_empty() || mem_tokens.is_empty() {
        return 0.0;
    }
    let hits = topic_tokens.intersection(&mem_tokens).count();
    hits as f32 / topic_tokens.len() as f32
}

/// Simple tokenizer: split on whitespace and common CJK-friendly boundaries.
fn segment_tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || c == '，' || c == '。' || c == '、' || c == '/' || c == ':' || c == '：')
        .filter(|s| s.len() >= 2)
}

/// Exponential time decay: score multiplier in (0.0, 1.0].
/// decay(0) = 1.0, decay(half_life) ≈ 0.5, decay(2×half_life) ≈ 0.25.
/// Floor at 0.1 so very old memories don't completely vanish.
fn time_decay(last_used: u64, now: u64) -> f32 {
    let age_secs = now.saturating_sub(last_used) as f64;
    let raw = (-age_secs * std::f64::consts::LN_2 / DECAY_HALF_LIFE_SECS).exp();
    (raw as f32).max(0.1)
}

fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
