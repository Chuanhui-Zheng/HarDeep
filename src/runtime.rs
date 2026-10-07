use crate::core::*;
use crate::tools::{ApprovalDecision, ApprovalRequest, BoxFuture};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

// ── memory ──────────────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryEntry {
    pub id: String,
    pub content: String,
    #[serde(default)] pub scope: String,
    #[serde(default)] pub tags: Vec<String>,
    #[serde(default)] pub created_at: Option<String>,
}
pub struct MemoryStore { pub home: PathBuf }
impl MemoryStore {
    pub fn new(home: &Path) -> Self { Self { home: home.to_path_buf() } }
    fn files(&self, cwd: Option<&Path>, home: &Path) -> (PathBuf, Option<PathBuf>) {
        let user = home_paths(home).memory;
        let project = cwd.map(|c| project_paths(c).memory);
        (user, project)
    }
    fn read_file(file: &Path, scope: &str) -> Result<Vec<MemoryEntry>> {
        let raw = match fs::read_to_string(file) { Ok(s) => s, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]), Err(e) => return Err(e.into()) };
        let mut entries = Vec::new();
        for line in raw.lines() {
            if line.trim().is_empty() { continue; }
            if let Ok(v) = serde_json::from_str::<Value>(line) {
