//! Dev-only helper: emits real TUI snapshots (ANSI truecolor, JSON array) for the
//! website demo GIF renderer. All rendering comes from the real Rust TuiApp.
use hardeep::commands::TuiLaunchOptions;
use hardeep::context::*;
use hardeep::core::*;
use hardeep::host::*;
use hardeep::tui::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

fn tmp(prefix: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

