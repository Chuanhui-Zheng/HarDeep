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
    assert_eq!(s1.meta.title, "Fix the context engine bug in folds please");
    assert_eq!(store.messages(&s1).len(), 3);
    let listed = store.list(false, Some(cwd.path()), None).unwrap();
    assert_eq!(listed.len(), 1);
    store.rename(&mut s1, "  Fold   review  ").unwrap();
    assert_eq!(s1.meta.title, "Fold review"); assert!(!s1.meta.title_auto);
    store.set_archived(&mut s1, true).unwrap();
    assert!(store.list(false, Some(cwd.path()), None).unwrap().is_empty());
    assert_eq!(store.list(true, Some(cwd.path()), None).unwrap().len(), 1);
    store.save_context(&s1.id, &ContextState { fold_end: 2, ..Default::default() }).unwrap();
    let forked = store.fork(&s1.id).unwrap();
    assert!(forked.meta.title.ends_with("(fork)")); assert_eq!(forked.meta.forked_from.as_deref(), Some(s1.id.as_str()));
    assert_eq!(store.messages(&forked).len(), 3);
    assert_eq!(store.load_context(&forked.id).unwrap().fold_end, 2);
    let (removed, backup) = store.truncate_messages(&mut s1, 1).unwrap();
    assert_eq!(removed, 2); assert!(backup.unwrap().contains("rewinds"));
    assert_eq!(store.messages(&s1).len(), 1);
    store.delete(&forked.id).unwrap();
    assert!(store.load(&forked.id).is_err());
    assert!(store.load("not-valid").is_err());
}

#[test]
fn checkpoints_restore_and_remove() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let store = CheckpointStore::new(home.path());
    let file = cwd.path().join("a.txt"); fs::write(&file, "before").unwrap();
    store.capture("ses_abc123", Some("t1"), &file, cwd.path()).unwrap();
    fs::write(&file, "after").unwrap();
    let newfile = cwd.path().join("new.txt");
    store.capture("ses_abc123", Some("t1"), &newfile, cwd.path()).unwrap();
    fs::write(&newfile, "created").unwrap();
    let records = store.list("ses_abc123").unwrap();
    assert_eq!(records.len(), 2);
    let (restored, backup_dir) = store.restore("ses_abc123", &records, cwd.path()).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "before");
    assert!(!newfile.exists());
    assert_eq!(restored.len(), 2);
    assert!(std::path::Path::new(&backup_dir).exists());
}

#[tokio::test]
async fn approval_broker_grants_and_cache() {
    let mut broker = ApprovalBroker::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls2 = calls.clone();
    let decisions: Arc<Mutex<Vec<ApprovalDecision>>> = Arc::new(Mutex::new(vec![ApprovalDecision::AllowOnce, ApprovalDecision::AllowOnce, ApprovalDecision::AllowExact, ApprovalDecision::AllowSession]));
    let decisions2 = decisions.clone();
    broker.set_handler(Arc::new(move |_req: ApprovalRequest| {
        let calls = calls2.clone(); let decisions = decisions2.clone();
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            let mut q = decisions.lock().unwrap();
