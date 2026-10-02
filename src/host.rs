use crate::context::*;
use crate::core::*;
use crate::mcp::{mcp_tool_full_name, McpManager};
use crate::provider::*;
use crate::runtime::*;
use crate::tools::*;
use async_trait::async_trait;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

// ── session store ───────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub id: String,
    #[serde(default = "d_untitled")] pub title: String,
    #[serde(default = "d_true_bool")] pub title_auto: bool,
    #[serde(default)] pub created_at: String,
    #[serde(default)] pub updated_at: String,
    #[serde(default)] pub cwd: String,
    #[serde(default)] pub provider: String,
    #[serde(default)] pub model: String,
    #[serde(default)] pub base_url: String,
    #[serde(default)] pub reasoning_effort: String,
    #[serde(default = "d_mode_s")] pub mode: String,
    #[serde(default = "d_pack_s")] pub tool_pack: String,
    #[serde(default)] pub parent_id: Option<String>,
    #[serde(default)] pub forked_from: Option<String>,
    #[serde(default)] pub archived: bool,
    #[serde(default)] pub depth: u32,
    #[serde(default)] pub spine: Option<Value>,
    #[serde(flatten)] pub extra: BTreeMap<String, Value>,
}
fn d_untitled() -> String { "Untitled session".into() }
fn d_true_bool() -> bool { true }
fn d_mode_s() -> String { "auto-edit".into() }
fn d_pack_s() -> String { "core".into() }
impl SessionMeta {
    pub fn spine_system(&self) -> String { self.spine.as_ref().and_then(|s| s.get("system")).and_then(Value::as_str).unwrap_or("").to_string() }
    pub fn plan(&self) -> Vec<Value> { self.extra.get("plan").and_then(Value::as_array).cloned().unwrap_or_default() }
    pub fn set_plan(&mut self, plan: Vec<Value>) { self.extra.insert("plan".into(), json!(plan)); }
    pub fn changes(&self) -> BTreeMap<String, String> { self.extra.get("changes").and_then(Value::as_object).map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default() }
    pub fn set_changes(&mut self, changes: &BTreeMap<String, String>) { self.extra.insert("changes".into(), json!(changes)); }
    pub fn last_request_usage(&self) -> Option<Value> { self.extra.get("lastRequestUsage").cloned().or_else(|| self.extra.get("lastUsage").cloned()) }
}
#[derive(Debug, Clone)]
