use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: &str = "0.1.0";

#[derive(Debug, Clone)]
pub struct HarDeepError {
    pub message: String,
    pub code: String,
    pub exit_code: i32,
}

impl HarDeepError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), code: "ERROR".into(), exit_code: 1 }
    }
    pub fn with_code(message: impl Into<String>, code: impl Into<String>, exit_code: i32) -> Self {
        Self { message: message.into(), code: code.into(), exit_code }
    }
    pub fn usage(message: impl Into<String>) -> Self {
        Self::with_code(message, "CLI_USAGE", 2)
    }
}

