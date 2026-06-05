use anyhow::Result;
use notify::{recommended_watcher, Event, EventKind, RecursiveMode, Watcher};
use std::path::Path;
use std::sync::mpsc as std_mpsc;
use tokio::sync::mpsc;
use tracing::{debug, error};

/// Watches a file for modifications and sends refresh signals
pub struct FileWatcher {
    _watcher: Box<dyn Watcher + Send>,
    event_rx: mpsc::UnboundedReceiver<String>,
}

impl FileWatcher {
    /// Start watching a file. Returns a FileWatcher that emits the file path on change.
    pub fn watch(file_path: &str) -> Result<Self> {
        let (event_tx, event_rx) = mpsc::unbounded_channel::<String>();
        let path = file_path.to_string();

        let (sync_tx, sync_rx) = std_mpsc::channel::<notify::Result<Event>>();

        let mut watcher = recommended_watcher(sync_tx)?;
        watcher.watch(Path::new(&path), RecursiveMode::NonRecursive)?;

        // Bridge sync notify events to async channel
        let path_clone = path.clone();
        std::thread::spawn(move || {
            while let Ok(event_result) = sync_rx.recv() {
                match event_result {
                    Ok(event) => {
                        if matches!(
                            event.kind,
                            EventKind::Modify(_) | EventKind::Create(_)
                        ) {
                            debug!(file = %path_clone, "File changed");
                            if event_tx.send(path_clone.clone()).is_err() {
                                break;
                            }
                        }
                    }
                    Err(e) => {
                        error!("Watch error: {}", e);
                    }
                }
            }
        });

        Ok(Self {
            _watcher: Box::new(watcher),
            event_rx,
        })
    }

    /// Receive the next file change event (blocking)
    pub async fn next_change(&mut self) -> Option<String> {
        self.event_rx.recv().await
    }

    /// Non-blocking check for pending file change events
    pub fn try_next_change(&mut self) -> Result<String, tokio::sync::mpsc::error::TryRecvError> {
        self.event_rx.try_recv()
    }
}
