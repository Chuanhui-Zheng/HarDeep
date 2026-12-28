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
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(name.as_str(), ".git" | "target" | "node_modules" | ".hardeep") { continue; }
        let p = entry.path();
        if p.is_dir() { walk(&p, out); } else { out.push(p); }
    }
}
fn tracked_text_files() -> Vec<PathBuf> {
    let mut all = Vec::new();
    for rel in [".", "src", "tests", "docs", "site", "npm", "workflows", ".github", "examples"] {
        let p = root().join(rel);
        if p.is_file() { all.push(p); } else { walk(&p, &mut all); }
    }
    all.sort(); all.dedup();
    all.into_iter().filter(|p| {
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        matches!(ext.as_str(), "md" | "html" | "js" | "mjs" | "json" | "css" | "sh" | "rs" | "swift" | "toml" | "yml" | "yaml" | "txt" | "lock") || p.file_name().and_then(|s| s.to_str()) == Some("LICENSE") || p.file_name().and_then(|s| s.to_str()) == Some("NOTICE")
    }).collect()
}

