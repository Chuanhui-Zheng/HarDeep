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
