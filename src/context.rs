use crate::core::*;
use crate::provider::*;
use async_trait::async_trait;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const FOLD_SYSTEM_PROMPT: &str = "You are HarDeep's chronicle compressor. Condense the supplied transcript segment into a dense, factual handoff that another instance of you will rely on after the original messages are folded away.\n\nRules:\n- Preserve the user's objective, explicit constraints, decisions, file paths, symbols, commands, test names, error messages, numeric results, and unresolved questions.\n- Attribute outcomes accurately: never claim a test passed or a file changed unless the transcript shows it.\n- Prefer short bullets under these headings: Objective, Decisions, Changes, Evidence, Open threads. Omit empty headings.\n- Do not add advice, greetings, or meta-commentary. Do not invent missing details.\n- Write at most 220 words. Use the same language as the user's latest request when practical, but keep code identifiers and paths verbatim.";

// ── tokens ──────────────────────────────────────────────────────────────
pub fn estimate_tokens_value(v: &Value) -> usize {
    match v {
        Value::String(s) => estimate_tokens(s),
        Value::Null => 0,
        other => estimate_tokens(&other.to_string()),
    }
}
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() { return 0; }
    let mut ascii = 0usize; let mut non_ascii = 0usize;
    for ch in text.chars() { if (ch as u32) < 128 { ascii += 1; } else { non_ascii += 1; } }
    (ascii as f64 * 0.3 + non_ascii as f64 * 0.62).ceil() as usize
}
pub fn estimate_message_tokens(m: &Message) -> usize {
