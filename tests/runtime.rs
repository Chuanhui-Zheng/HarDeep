use hardeep::core::*;
use hardeep::context::ContextState;
use hardeep::provider::Message;
use hardeep::host::*;
use hardeep::mcp::*;
use hardeep::runtime::*;
use hardeep::tools::*;
use serde_json::{json, Value};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn base_config() -> Value {
    json!({
        "provider": "test", "model": "test-model", "reasoningEffort": "high", "mode": "auto-edit", "theme": "abyss", "toolPack": "core",
        "models": {"test-model": {"label":"Test model","contextWindow":1000000,"maxOutput":65536,"reasoning":true,"supportsEffort":false,"defaultEffort":"high","efforts":["high"]}},
        "providers": {"test": {"kind":"openai-compatible","label":"Test endpoint","baseUrl":"https://example.invalid/v1","enabled":true,"models":["test-model","test-model-2"],"modelMeta":{}}}
    })
}
fn write_json(path: &std::path::Path, value: &Value) { if let Some(p) = path.parent() { fs::create_dir_all(p).unwrap(); } fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap(); }

#[test]
fn session_store_lifecycle() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let store = SessionStore::new(home.path());
    let spine = json!({"system":"SPINE","toolPack":"core"});
    let mut s1 = store.create(cwd.path(), "deepseek", "deepseek-flash", "", "max", "auto-edit", "core", spine, None, None, None, 0).unwrap();
    assert!(s1.id.starts_with("ses_") && s1.id.len() == 20);
    assert_eq!(s1.meta.title, "Untitled session");
    store.append_message(&mut s1, Message::user("Fix the context engine bug in folds please"), Some("t1")).unwrap();
    store.append_message(&mut s1, Message::new("assistant", json!("On it")), Some("t1")).unwrap();
    store.append_message(&mut s1, Message::user("Second request should not rename"), Some("t2")).unwrap();
