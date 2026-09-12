use crate::core::*;
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const ANTHROPIC_VERSION: &str = "2023-06-01";
static CRYPTO_INIT: Once = Once::new();
pub fn install_crypto() {
    CRYPTO_INIT.call_once(|| { let _ = rustls::crypto::ring::default_provider().install_default(); });
}
pub const SUMMARY_PROMPT_VERSION: &str = "tide-fold-v1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FunctionCall {
    pub name: String,
    #[serde(default)]
    pub arguments: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default = "d_function")]
    pub kind: String,
    pub function: FunctionCall,
}
fn d_function() -> String { "function".into() }
impl ToolCall {
    pub fn new(name: &str, args: &str, index: usize) -> Self {
        let id = make_tool_call_id(name, args, index);
        Self { id, kind: "function".into(), function: FunctionCall { name: name.into(), arguments: args.into() } }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    #[serde(default)]
    pub content: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}
impl Message {
    pub fn new(role: &str, content: Value) -> Self { Self { role: role.into(), content, reasoning_content: None, tool_calls: None, tool_call_id: None, name: None } }
    pub fn user(text: &str) -> Self { Self::new("user", json!(text)) }
    pub fn system(text: &str) -> Self { Self::new("system", json!(text)) }
    pub fn tool(call_id: &str, name: &str, content: &str) -> Self {
        Self { role: "tool".into(), content: json!(content), reasoning_content: None, tool_calls: None, tool_call_id: Some(call_id.into()), name: Some(name.into()) }
    }
    pub fn text(&self) -> String { content_to_text(&self.content) }
