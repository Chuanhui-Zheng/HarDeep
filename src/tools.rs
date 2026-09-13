use crate::core::*;
use crate::context::{EvidenceStore, RecallResult};
use crate::provider::content_to_text;
use crate::runtime::{MemoryStore, SkillStore};
use base64::Engine;
use futures_util::Future;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;
pub type ToolFn = Arc<dyn Fn(Value, ToolContext) -> BoxFuture<Result<ToolOutput>> + Send + Sync>;
pub type ApproveFn = Arc<dyn Fn(ApprovalRequest) -> BoxFuture<ApprovalDecision> + Send + Sync>;

// ── permissions ─────────────────────────────────────────────────────────
pub const MODE_INFO: [(&str, &str); 4] = [
    ("plan", "Read-only research. No writes, shell, network, or memory writes."),
    ("suggest", "Reads are free. Every edit, shell command, or network call asks first."),
    ("auto-edit", "Workspace edits proceed; shell, network, and other risky actions ask first."),
    ("full-auto", "All actions proceed within the sandbox policy. Explicit deny rules still win."),
];
pub fn cycle_mode(mode: &str, reverse: bool) -> String {
