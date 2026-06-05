use std::time::Instant;
use crate::services::modes::CreativeMode;
use vibe_protocol::domain::Message;

/// Aggregate root: manages a single conversation's state
#[allow(dead_code)]
pub struct Conversation {
    pub id: String,
    pub messages: Vec<Message>,
    pub resident_file: Option<String>,
    pub skill: Option<String>,
    /// Injected long-term memory context (from MemoryStore)
    pub memory_context: Option<String>,
    /// LLM-compressed summary of trimmed older messages
    pub compressed_summary: Option<String>,
    /// Current creative mode (Normal / Genesis / Flow)
    pub mode: CreativeMode,
    /// Monotonic timestamp of last activity (for idle eviction)
    pub last_active: Instant,
}

impl Conversation {
    pub fn new(id: String) -> Self {
        Self {
            id,
            messages: Vec::new(),
            resident_file: None,
            skill: None,
            memory_context: None,
            compressed_summary: None,
            mode: CreativeMode::Normal,
            last_active: Instant::now(),
        }
    }

    pub fn add_message(&mut self, msg: Message) {
        self.messages.push(msg);
        self.last_active = Instant::now();
    }

    #[allow(dead_code)]
    pub fn touch(&mut self) {
        self.last_active = Instant::now();
    }

    #[allow(dead_code)]
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    pub fn idle_secs(&self) -> u64 {
        self.last_active.elapsed().as_secs()
    }
}

impl Clone for Conversation {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            messages: self.messages.clone(),
            resident_file: self.resident_file.clone(),
            skill: self.skill.clone(),
            memory_context: self.memory_context.clone(),
            compressed_summary: self.compressed_summary.clone(),
            mode: self.mode.clone(),
            last_active: self.last_active,
        }
    }
}
