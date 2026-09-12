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
