//! File-backed cache for large HTML preview payloads.
//!
//! Instead of sending 500KB+ HTML strings through IPC, the preview process
//! writes HTML to a temp file and passes only the cache key (file path).

use anyhow::{Context, Result};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tracing::{debug, warn};

const CACHE_DIR_NAME: &str = ".vibe_cache";
const MAX_CACHE_AGE: Duration = Duration::from_secs(3600); // 1 hour

pub struct CacheManager {
    cache_dir: PathBuf,
}

impl CacheManager {
    pub fn new() -> Self {
        let cache_dir = std::env::temp_dir().join(CACHE_DIR_NAME);
        if let Err(e) = std::fs::create_dir_all(&cache_dir) {
            warn!("Failed to create cache dir: {}", e);
        }
        Self { cache_dir }
    }

    /// Write HTML content to a cache file, return the absolute path as cache_key
    pub fn write(&self, file: &str, page: usize, html: &str) -> Result<String> {
        let key = Self::make_key(file, page);
        let path = self.cache_dir.join(&key);
        std::fs::write(&path, html).with_context(|| format!("Failed to write cache: {:?}", path))?;
        debug!(key = %key, size = html.len(), "Wrote preview cache");
        Ok(path.to_string_lossy().into_owned())
    }

    /// Read cached HTML content by cache_key (absolute path)
    pub fn read(&self, cache_key: &str) -> Result<String> {
        let path = PathBuf::from(cache_key);
        // Security: ensure path is within cache_dir
        if !path.starts_with(&self.cache_dir) {
            anyhow::bail!("Invalid cache key: path traversal detected");
        }
        std::fs::read_to_string(&path).with_context(|| format!("Failed to read cache: {:?}", path))
    }

    /// Clean up cache files older than MAX_CACHE_AGE
    pub fn cleanup(&self) {
        let cutoff = SystemTime::now() - MAX_CACHE_AGE;
        let mut removed = 0;
        if let Ok(entries) = std::fs::read_dir(&self.cache_dir) {
            for entry in entries.flatten() {
                if let Ok(metadata) = entry.metadata() {
                    if let Ok(modified) = metadata.modified() {
                        if modified < cutoff {
                            if std::fs::remove_file(entry.path()).is_ok() {
                                removed += 1;
                            }
                        }
                    }
                }
            }
        }
        if removed > 0 {
            debug!("Cleaned up {} stale cache files", removed);
        }
    }

    fn make_key(file: &str, page: usize) -> String {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        file.hash(&mut hasher);
        page.hash(&mut hasher);
        format!("{:016x}_p{}.html", hasher.finish(), page)
    }
}

impl Default for CacheManager {
    fn default() -> Self {
        Self::new()
    }
}
