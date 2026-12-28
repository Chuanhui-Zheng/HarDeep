use hardeep::runtime::validate_workflow;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")) }
fn read(rel: &str) -> String { fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}")) }
fn exists(rel: &str) -> bool { root().join(rel).exists() }
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.exists() { return; }
