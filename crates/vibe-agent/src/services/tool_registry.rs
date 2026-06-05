use std::collections::HashMap;
use vibe_protocol::domain::ToolDef;

/// A tool domain groups related tools with their routing method prefix.
/// Example: "office" domain maps tool "officecli" → executor method "executor.office".
#[allow(dead_code)]
pub struct ToolDomain {
    pub name: String,
    pub description: String,
    pub tools: Vec<ToolDef>,
    /// Maps tool function name → IPC method to call on the gateway.
    /// Example: "officecli" → "executor.office"
    pub routes: HashMap<String, String>,
    /// Optional system prompt fragment to inject when this domain is active.
    pub system_context: Option<String>,
}

/// Registry of all available tool domains. The Agent loads domains at startup
/// and can dynamically activate/deactivate them based on conversation context.
pub struct ToolRegistry {
    domains: Vec<ToolDomain>,
    /// Tools that don't route to any child process (handled in-agent).
    signal_tools: Vec<ToolDef>,
    signal_names: Vec<String>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            domains: Vec::new(),
            signal_tools: Vec::new(),
            signal_names: Vec::new(),
        }
    }

    /// Register a tool domain (e.g. "office", "code", "data").
    pub fn register_domain(&mut self, domain: ToolDomain) {
        self.domains.push(domain);
    }

    /// Register a signal tool (handled in-agent, no IPC routing).
    pub fn register_signal(&mut self, tool: ToolDef) {
        self.signal_names.push(tool.function.name.clone());
        self.signal_tools.push(tool);
    }

    /// Get all tool definitions (for LLM).
    pub fn all_tools(&self) -> Vec<ToolDef> {
        let mut tools: Vec<ToolDef> = Vec::new();
        for domain in &self.domains {
            tools.extend(domain.tools.iter().cloned());
        }
        tools.extend(self.signal_tools.iter().cloned());
        tools
    }

    /// Resolve a tool function name to its IPC method, or None if it's a signal tool.
    pub fn resolve_route(&self, tool_name: &str) -> Option<&str> {
        for domain in &self.domains {
            if let Some(method) = domain.routes.get(tool_name) {
                return Some(method.as_str());
            }
        }
        None
    }

    /// Check if a tool is a signal tool (handled in-agent).
    pub fn is_signal(&self, tool_name: &str) -> bool {
        self.signal_names.contains(&tool_name.to_string())
    }

    /// Collect system context fragments from all active domains.
    pub fn system_context_fragments(&self) -> Vec<&str> {
        self.domains
            .iter()
            .filter_map(|d| d.system_context.as_deref())
            .collect()
    }

    /// Get domain names for logging/display.
    pub fn domain_names(&self) -> Vec<&str> {
        self.domains.iter().map(|d| d.name.as_str()).collect()
    }
}

/// Build the default VibeOffice tool registry.
pub fn build_default_registry() -> ToolRegistry {
    let mut registry = ToolRegistry::new();

    // Office domain
    let office_domain = ToolDomain {
        name: "office".into(),
        description: "Office document manipulation via OfficeCLI".into(),
        tools: vec![super::tool_defs::office_tool()],
        routes: [("officecli".into(), "executor.office".into())]
            .into_iter()
            .collect(),
        system_context: Some(super::tool_defs::OFFICE_CONTEXT.to_string()),
    };
    registry.register_domain(office_domain);

    // File domain
    let file_domain = ToolDomain {
        name: "file".into(),
        description: "File read/write/edit operations".into(),
        tools: vec![
            super::tool_defs::read_file_tool(),
            super::tool_defs::write_file_tool(),
            super::tool_defs::edit_file_tool(),
        ],
        routes: [
            ("read_file".into(), "executor.file_read".into()),
            ("write_file".into(), "executor.file_write".into()),
            ("edit_file".into(), "executor.file_edit".into()),
        ]
        .into_iter()
        .collect(),
        system_context: None,
    };
    registry.register_domain(file_domain);

    // PDF domain
    let pdf_domain = ToolDomain {
        name: "pdf".into(),
        description: "PDF manipulation operations".into(),
        tools: vec![super::tool_defs::pdf_tool()],
        routes: [("pdf".into(), "executor.pdf".into())]
            .into_iter()
            .collect(),
        system_context: None,
    };
    registry.register_domain(pdf_domain);

    // Signal tools (handled in-agent, no IPC)
    registry.register_signal(super::tool_defs::ask_user_tool());
    registry.register_signal(super::tool_defs::think_tool());
    registry.register_signal(super::tool_defs::manage_memory_tool());

    registry
}
