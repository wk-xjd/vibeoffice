use std::time::Instant;

/// Aggregate root: manages the state of document operations
pub struct DocumentSession {
    resident_file: Option<ResidentFile>,
    officecli_path: String,
}

struct ResidentFile {
    path: String,
    opened_at: Instant,
}

impl DocumentSession {
    pub fn new(officecli_path: String) -> Self {
        Self {
            resident_file: None,
            officecli_path,
        }
    }

    pub fn officecli_path(&self) -> &str {
        &self.officecli_path
    }

    /// Ensure the given file is the currently resident (opened) file.
    /// Returns CLI args needed to switch resident files, if any.
    pub fn ensure_resident(&mut self, file: &str) -> Vec<Vec<String>> {
        let mut commands = Vec::new();

        let needs_switch = match &self.resident_file {
            Some(r) => r.path != file,
            None => true,
        };

        if needs_switch {
            // Close old file if one is open
            if let Some(old) = self.resident_file.take() {
                commands.push(vec!["close".into(), old.path]);
            }
            // Open new file
            commands.push(vec!["open".into(), file.into()]);
            self.resident_file = Some(ResidentFile {
                path: file.to_string(),
                opened_at: Instant::now(),
            });
        }

        commands
    }

    pub fn current_resident(&self) -> Option<&str> {
        self.resident_file.as_ref().map(|r| r.path.as_str())
    }
}
