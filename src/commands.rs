use crate::core::*;
use crate::context::*;
use crate::host::*;
use crate::provider::*;
use crate::runtime::*;
use crate::tools::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex as AsyncMutex;
use std::sync::Arc;

pub fn general_help() -> String {
    format!("HarDeep {VERSION} — a DeepSeek-native terminal coding agent with a tide-staged context economy

