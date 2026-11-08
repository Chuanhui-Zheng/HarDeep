use async_trait::async_trait;
use hardeep::context::*;
use hardeep::core::*;
use hardeep::provider::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tempfile::TempDir;

fn info() -> ModelInfo {
    ModelInfo { id: "deepseek-test".into(), label: "test".into(), provider: "test".into(), context_window: 4000, max_output: 800, reasoning: true, supports_effort: true, default_effort: "high".into(), efforts: vec!["low".into(), "high".into()], note: String::new() }
}
fn test_cfg(custom: impl FnOnce(&mut ContextConfig)) -> ContextConfig {
    let mut c = ContextConfig { compact_at: 0.5, critical_at: 0.8, target: 0.35, capsule_chars: 800, duplicate_chars: 100, fold_min_messages: 3, fold_max_chars: 6000, summary_max_tokens: 220, ..Default::default() };
    custom(&mut c); c
}
fn bash_output(tag: &str, lines: usize) -> String {
    (1..=lines).map(|i| if i == 23 { format!("FAIL tests/{tag}.test.js > case {tag} > rejects broken boundary") } else if i == 37 { format!("Expected: {tag}-expected-value  Received: {tag}-actual-value") } else { format!("line {i}: trace detail for {tag} — lorem ipsum dolor sit amet consectetur adipiscing elit") }).collect::<Vec<_>>().join("\n")
}
fn user_turn(tag: &str, size: usize) -> Vec<Message> {
    let prompt = format!("Investigate failure {tag} in module {tag}.js and report the root cause. {}", "Please keep the fix minimal and verify with tests. ".repeat(5));
    let _ = size;
    let output = bash_output(tag, 16);
    let output: String = output.chars().take(650).collect();
    vec![
        Message::user(&prompt),
        Message { role: "assistant".into(), content: json!(""), reasoning_content: Some(format!("Reasoning for {tag}: {}", "trace the call path and inspect the failing assertion carefully before editing. ".repeat(2))), tool_calls: Some(vec![ToolCall { id: format!("call_{tag}"), kind: "function".into(), function: FunctionCall { name: "bash".into(), arguments: json!({"command": format!("node --test tests/{tag}.test.js")}).to_string() } }]), tool_call_id: None, name: None },
        Message::tool(&format!("call_{tag}"), "bash", &output),
        Message::new("assistant", json!(format!("Root cause for {tag}: {}", "the boundary check compares the wrong index. Next I will patch it and rerun the focused suite. ".repeat(2)))),
    ]
}
fn conversation(turns: usize) -> Vec<Message> { (0..turns).flat_map(|i| user_turn(&format!("case{i}"), 240)).collect() }

struct CountingSummarizer { calls: Arc<AtomicUsize>, text: String, fail: bool }
#[async_trait]
impl Summarizer for CountingSummarizer {
    async fn summarize(&self, _system: &str, _user: &str, _max_tokens: usize, _scope: &str, _model: &str) -> std::result::Result<String, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail { Err("upstream unavailable".into()) } else { Ok(self.text.clone()) }
    }
}

#[test]
fn token_estimator_deterministic_and_budget() {
    assert_eq!(estimate_tokens(""), 0);
    assert_eq!(estimate_tokens("abcd"), 2);
    assert_eq!(estimate_tokens("中文"), 2);
    assert!(estimate_tokens("中文") > estimate_tokens("ab"));
    let m = Message::user("hello");
    assert_eq!(estimate_message_tokens(&m), estimate_tokens("hello") + 4);
    let complex = Message { role: "assistant".into(), content: json!("x"), reasoning_content: Some("think".into()), tool_calls: Some(vec![ToolCall { id: "1".into(), kind: "function".into(), function: FunctionCall { name: "bash".into(), arguments: "{\"command\":\"ls\"}".into() } }]), tool_call_id: None, name: None };
    assert!(estimate_message_tokens(&complex) > 10);
    let b = input_budget(1_000_000, 65_536);
    assert_eq!((b.window, b.reserve, b.usable), (1_000_000, 65_536, 934_464));
    assert_eq!(output_request_tokens(65_536), 65_536);
    let b2 = input_budget(131_072, 8_192);
    assert_eq!((b2.window, b2.reserve, b2.usable), (131_072, 8_192, 122_880));
}

#[test]
fn evidence_store_hash_pages_searches_and_rejects_traversal() {
