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

#[test]
fn pure_rust_invariant_allowed_js_and_removed_artifacts() {
    // Core implementation, CLI, tests and examples are Rust. Only packaging + static site may be JS.
    let allowed_js: BTreeSet<&str> = ["npm/cli.js", "npm/install.js", "site/app.js"].into_iter().collect();
    let mut seen_js = BTreeSet::new();
    let mut files = Vec::new(); walk(&root(), &mut files);
    for f in files {
        let rel = f.strip_prefix(root()).unwrap().to_string_lossy().replace('\\', "/");
        if rel.ends_with(".js") || rel.ends_with(".mjs") || rel.ends_with(".cjs") {
            assert!(allowed_js.contains(rel.as_str()), "unexpected JavaScript file outside thin npm installer/site: {rel}");
            seen_js.insert(rel.clone());
        }
    }
    assert_eq!(seen_js.iter().map(String::as_str).collect::<BTreeSet<_>>(), allowed_js);
    for rust_dir in ["src", "tests", "examples"] {
        let mut list = Vec::new(); walk(&root().join(rust_dir), &mut list);
        assert!(list.iter().all(|p| {
            let ext = p.extension().and_then(|s| s.to_str());
            ext == Some("rs") || ext == Some("swift") || p.components().any(|c| c.as_os_str() == "fixtures")
        }), "{rust_dir} contains non-Rust implementation files");
    }
    assert!(exists("Cargo.toml") && exists("Cargo.lock") && exists("src/lib.rs") && exists("src/main.rs"));
    let cargo = read("Cargo.toml");
    assert!(cargo.contains("name = \"hardeep\"") && cargo.contains("version = \"0.9.0\""));
    for removed in ["benchmarks", "test/mock-server.js", "scripts/pty-smoke.py", "bin/hardeep.js", "src/cli.js", "scripts/check.js", "scripts/render-demo.js"] {
        assert!(!exists(removed), "removed artifact still present: {removed}");
    }
    // No mentions of another harness anywhere in tracked text.
    let other = ["ri", "sso"].concat();
    let mut offenders = Vec::new();
    for f in tracked_text_files() {
        let rel = f.strip_prefix(root()).unwrap().to_string_lossy().to_string();
        if rel == "tests/docs_site.rs" { continue; }
