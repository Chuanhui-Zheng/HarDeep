use async_trait::async_trait;
use hardeep::context::*;
use hardeep::core::*;
use hardeep::provider::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

fn info() -> ModelInfo {
    ModelInfo { id: "deepseek-test".into(), label: "test".into(), provider: "test".into(), context_window: 4000, max_output: 800, reasoning: true, supports_effort: true, default_effort: "high".into(), efforts: vec!["low".into(), "high".into()], note: String::new(), vision: false, supports_thinking_toggle: false, thinking_default: true, reasoning_echo: "current-turn".into(), supports_tool_choice: true, supports_strict_tools: false, supports_server_tools: false, supports_prefix_continuation: false, deprecated: false, pricing: None }
}
fn test_cfg(custom: impl FnOnce(&mut ContextConfig)) -> ContextConfig {
    let mut c = ContextConfig { compact_at: 0.5, compact_at_tokens: 0, critical_at: 0.8, target: 0.35, capsule_chars: 800, duplicate_chars: 100, fold_min_messages: 3, fold_max_chars: 6000, summary_max_tokens: 220, ..Default::default() };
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
        Message { role: "assistant".into(), content: json!(""), reasoning_content: Some(format!("Reasoning for {tag}: {}", "trace the call path and inspect the failing assertion carefully before editing. ".repeat(2))), tool_calls: Some(vec![ToolCall { id: format!("call_{tag}"), kind: "function".into(), function: FunctionCall { name: "bash".into(), arguments: json!({"command": format!("node --test tests/{tag}.test.js")}).to_string() }, thought_signature: None }]), tool_call_id: None, name: None , thought_signature: None },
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
    let complex = Message { role: "assistant".into(), content: json!("x"), reasoning_content: Some("think".into()), tool_calls: Some(vec![ToolCall { id: "1".into(), kind: "function".into(), function: FunctionCall { name: "bash".into(), arguments: "{\"command\":\"ls\"}".into() }, thought_signature: None }]), tool_call_id: None, name: None , thought_signature: None };
    assert!(estimate_message_tokens(&complex) > 10);
    let b = input_budget(1_000_000, 65_536);
    assert_eq!((b.window, b.reserve, b.usable), (1_000_000, 65_536, 934_464));
    assert_eq!(output_request_tokens(65_536), 65_536);
    let b2 = input_budget(131_072, 8_192);
    assert_eq!((b2.window, b2.reserve, b2.usable), (131_072, 8_192, 122_880));
}

#[test]
fn evidence_store_hash_pages_searches_and_rejects_traversal() {
    let dir = TempDir::new().unwrap();
    let store = EvidenceStore::new(Some(dir.path().to_path_buf()));
    let content = (1..=300).map(|i| format!("line {i}: {}", if i == 188 { "needle-error-xyz" } else { "payload data" })).collect::<Vec<_>>().join("\n");
    let info = store.put(&content, Some("bash"));
    assert!(info.id.starts_with("ev_") && info.id.len() == 19);
    assert_eq!(info.lines, 300);
    assert_eq!(store.get(&info.id).unwrap(), content);
    let page = store.recall(&info.id, "", 10, 3, 12000).unwrap();
    assert!(page.text.contains("10 │ line 10")); assert!(page.text.contains("12 │ line 12")); assert_eq!(page.mode, "page");
    let search = store.recall(&info.id, "needle-error", 1, 120, 12000).unwrap();
    assert!(search.text.contains("188 │ line 188: needle-error-xyz")); assert!(search.text.contains("187 │")); assert_eq!(search.mode, "search");
    assert!(store.recall(&info.id, "does-not-exist", 1, 120, 12000).unwrap().text.contains("No lines matched"));
    assert!(store.get("../../etc/passwd").is_none());
    assert!(store.recall("ev_zzzz", "", 1, 10, 1000).is_none());
    let again = store.put(&content, Some("bash"));
    assert_eq!(again.id, info.id);
}

#[test]
fn capsules_keep_key_lines_and_cut_tokens() {
    let content = bash_output("alpha", 70);
    let key = extract_key_lines(&content, 14, 1200);
    assert!(key.contains("FAIL tests/alpha.test.js"));
    assert!(key.contains("Expected: alpha-expected-value"));
    let store = EvidenceStore::new(None);
    let info = store.put(&content, None);
    let capsule = render_capsule(&info.id, &content, "bash", info.chars, info.lines);
    assert!(capsule.starts_with("[evidence capsule ev_"));
    assert!(capsule.contains("status=error") && capsule.contains("key lines"));
    assert!((estimate_tokens(&capsule) as f64) < estimate_tokens(&content) as f64 * 0.35);
    assert_eq!(store.recall(&info.id, "line 55", 1, 120, 12000).unwrap().id, info.id);
}

#[test]
fn reasoning_burn_capsule_and_dedupe() {
    let dir = TempDir::new().unwrap();
    let store = EvidenceStore::new(Some(dir.path().to_path_buf()));
    let mut engine = ContextEngine::new(info(), test_cfg(|_| {}), None, None, store.clone(), None);
    let messages = vec![
        Message::user("first"),
        Message { role: "assistant".into(), content: json!("old answer"), reasoning_content: Some("OLD-REASONING-MUST-GO".into()), tool_calls: None, tool_call_id: None, name: None , thought_signature: None },
        Message::user("second"),
        Message { role: "assistant".into(), content: json!(""), reasoning_content: Some("CURRENT-REASONING-KEEP".into()), tool_calls: Some(vec![ToolCall { id: "c1".into(), kind: "function".into(), function: FunctionCall { name: "read_file".into(), arguments: "{\"path\":\"a.js\"}".into() }, thought_signature: None }]), tool_call_id: None, name: None , thought_signature: None },
        Message::tool("c1", "read_file", "file body"),
        Message { role: "assistant".into(), content: json!("working"), reasoning_content: Some("ALSO-CURRENT-KEEP".into()), tool_calls: None, tool_call_id: None, name: None , thought_signature: None },
    ];
    let assembled = engine.build_provider_messages("sys", &messages, &[]);
    assert!(assembled.messages[2].reasoning_content.is_none());
    assert!(assembled.messages[4].reasoning_content.as_deref().unwrap_or("").contains("CURRENT-REASONING-KEEP"));
    assert!(assembled.messages[6].reasoning_content.as_deref().unwrap_or("").contains("ALSO-CURRENT-KEEP"));
    assert_eq!(assembled.ledger.counts.reasoning_messages_dropped, 1);
    assert!(assembled.ledger.savings.reasoning_dropped > 0);
    // capsule
    let huge = bash_output("huge", 240);
    let messages = vec![
        Message::user("run the suite"),
        Message { role: "assistant".into(), content: json!(""), reasoning_content: None, tool_calls: Some(vec![ToolCall { id: "t1".into(), kind: "function".into(), function: FunctionCall { name: "bash".into(), arguments: "{\"command\":\"node --test\"}".into() }, thought_signature: None }]), tool_call_id: None, name: None , thought_signature: None },
        Message::tool("t1", "bash", &huge),
        Message::new("assistant", json!("checking")),
    ];
    let mut engine = ContextEngine::new(info(), test_cfg(|_| {}), None, None, store.clone(), None);
    let assembled = engine.build_provider_messages("sys", &messages, &[]);
    let tool_msg = assembled.messages.iter().find(|m| m.role == "tool").unwrap();
    let text = tool_msg.text();
    assert!(text.starts_with("[evidence capsule ev_"));
    assert!(text.contains("status=error") && text.contains("FAIL tests/huge.test.js"));
    let id = regex::Regex::new(r"ev_[a-f0-9]{16}").unwrap().find(&text).unwrap().as_str().to_string();
    assert_eq!(std::fs::read_to_string(dir.path().join(format!("{id}.txt"))).unwrap(), huge);
    assert_eq!(store.get(&id).unwrap(), huge);
    assert!((assembled.ledger.used_tokens as f64) < assembled.ledger.raw_used_tokens as f64 * 0.5);
    assert_eq!(assembled.ledger.counts.capsules, 1);
    // dedupe long and short
    let repeated = bash_output("repeat", 30);
    let messages = vec![
        Message::user("find the failure"),
        Message { role: "assistant".into(), content: json!(""), reasoning_content: None, tool_calls: Some(vec![ToolCall { id: "a".into(), kind: "function".into(), function: FunctionCall { name: "grep".into(), arguments: "{\"pattern\":\"x\"}".into() }, thought_signature: None }]), tool_call_id: None, name: None , thought_signature: None },
        Message::tool("a", "grep", &repeated),
        Message::new("assistant", json!("retry")),
        Message { role: "assistant".into(), content: json!(""), reasoning_content: None, tool_calls: Some(vec![ToolCall { id: "b".into(), kind: "function".into(), function: FunctionCall { name: "grep".into(), arguments: "{\"pattern\":\"x\"}".into() }, thought_signature: None }]), tool_call_id: None, name: None , thought_signature: None },
        Message::tool("b", "grep", &repeated),
        Message::new("assistant", json!("done")),
    ];
    let mut engine = ContextEngine::new(info(), test_cfg(|_| {}), None, None, EvidenceStore::new(None), None);
    let assembled = engine.build_provider_messages("sys", &messages, &[]);
    let tools: Vec<Message> = assembled.messages.iter().filter(|m| m.role == "tool").cloned().collect();
    assert!(tools[0].text().starts_with("[evidence capsule"));
    assert!(tools[1].text().starts_with("[duplicate tool output → see message #3]"));
    assert_eq!(assembled.ledger.counts.deduped, 1);
    assert!(assembled.ledger.savings.deduped > 0);
    let short = "abcdefghij".repeat(16);
    let msgs = vec![
        Message::user("u"),
        Message { role: "assistant".into(), content: json!(""), reasoning_content: None, tool_calls: Some(vec![ToolCall { id: "1".into(), kind: "function".into(), function: FunctionCall { name: "read_file".into(), arguments: "{\"path\":\"a\"}".into() }, thought_signature: None }]), tool_call_id: None, name: None , thought_signature: None },
        Message::tool("1", "read_file", &short),
        Message::new("assistant", json!("x")),
        Message { role: "assistant".into(), content: json!(""), reasoning_content: None, tool_calls: Some(vec![ToolCall { id: "2".into(), kind: "function".into(), function: FunctionCall { name: "read_file".into(), arguments: "{\"path\":\"a\"}".into() }, thought_signature: None }]), tool_call_id: None, name: None , thought_signature: None },
        Message::tool("2", "read_file", &short),
        Message::new("assistant", json!("y")),
    ];
    let mut engine2 = ContextEngine::new(info(), test_cfg(|_| {}), None, None, EvidenceStore::new(None), None);
    let out = engine2.build_provider_messages("s", &msgs, &[]);
    let tool_msgs: Vec<Message> = out.messages.iter().filter(|m| m.role == "tool").cloned().collect();
    assert_eq!(tool_msgs[0].text(), short);
    assert!(tool_msgs[1].text().starts_with("[duplicate tool output"));
}

#[test]
fn fold_cut_respects_tool_pairs_and_tail_budget() {
    let messages = vec![
        Message::user(""), Message { role: "assistant".into(), content: json!(""), reasoning_content: None, tool_calls: Some(vec![]), tool_call_id: None, name: None , thought_signature: None },
        Message::tool("t", "x", ""), Message::new("assistant", json!("")), Message::tool("t2", "x", ""), Message::new("assistant", json!("")), Message::user(""), Message::new("assistant", json!("")),
    ];
    let tokens = vec![100, 100, 500, 100, 500, 100, 100, 100];
    assert_eq!(choose_fold_cut(&messages, 0, &tokens, 300, 3), Some(5));
    assert_eq!(choose_fold_cut(&messages, 0, &tokens, 700, 3), Some(5));
    assert_eq!(choose_fold_cut(&messages, 0, &tokens, 10, 3), Some(7));
    assert_eq!(choose_fold_cut(&messages, 0, &[1, 2], 10, 3), None);
    assert_eq!(choose_fold_cut(&messages, 6, &tokens, 10, 3), None);
}

#[tokio::test]
async fn cold_warm_and_critical_compaction() {
    let messages = conversation(4);
    let calls = Arc::new(AtomicUsize::new(0));
    let summarizer: Arc<dyn Summarizer> = Arc::new(CountingSummarizer { calls: calls.clone(), text: "## Objective\nSummarized compactly with key files and decisions.".into(), fail: false });
    let mut cold = ContextEngine::new(info(), test_cfg(|_| {}), None, Some(summarizer.clone()), EvidenceStore::new(None), None);
    let before = cold.build_provider_messages("SYS", &messages, &[]);
    assert!(before.ledger.ratio >= 0.5 && before.ledger.ratio < 0.6, "ratio {}", before.ledger.ratio);
    let cold_res = cold.prepare("SYS", &messages, &[], Some(&LastUsageInfo { input_tokens: 1000, cache_hit_rate: 0.0 }), false).await.unwrap();
    assert!(cold_res.ledger.compacted && !cold_res.ledger.deferred);
    assert!(cold_res.ledger.ratio < before.ledger.ratio);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let mut warm = ContextEngine::new(info(), test_cfg(|_| {}), None, Some(summarizer.clone()), EvidenceStore::new(None), None);
    let warm_res = warm.prepare("SYS", &messages, &[], Some(&LastUsageInfo { input_tokens: 1000, cache_hit_rate: 0.82 }), false).await.unwrap();
    assert!(!warm_res.ledger.compacted && warm_res.ledger.deferred);
    assert_eq!(warm_res.ledger.defer_reason.as_deref(), Some("warm-prefix-hold"));
    assert_eq!(warm.state.compaction_count, 0);
    let extended = conversation(5);
    let mut warm_edge = ContextEngine::new(info(), test_cfg(|_| {}), None, Some(summarizer.clone()), EvidenceStore::new(None), None);
    let edge_before = warm_edge.build_provider_messages("SYS", &extended, &[]);
    assert!(edge_before.ledger.ratio >= 0.6, "edge {}", edge_before.ledger.ratio);
    let edge_res = warm_edge.prepare("SYS", &extended, &[], Some(&LastUsageInfo { input_tokens: 1000, cache_hit_rate: 0.9 }), false).await.unwrap();
    assert!(edge_res.ledger.compacted);
    let mut hot = ContextEngine::new(info(), test_cfg(|c| { c.compact_at = 0.2; c.critical_at = 0.3; c.target = 0.25; c.fold_min_messages = 3; }), None, Some(summarizer), EvidenceStore::new(None), None);
    let hot_res = hot.prepare("SYS", &messages, &[], Some(&LastUsageInfo { input_tokens: 1000, cache_hit_rate: 0.99 }), false).await.unwrap();
    assert!(hot_res.ledger.compacted);
}

struct CapturingSummarizer { prompts: Arc<Mutex<Vec<String>>>, text: String }
#[async_trait]
impl Summarizer for CapturingSummarizer {
    async fn summarize(&self, _system: &str, user: &str, _max_tokens: usize, _scope: &str, _model: &str) -> std::result::Result<String, String> {
        self.prompts.lock().unwrap().push(user.to_string());
        Ok(self.text.clone())
    }
}

#[tokio::test]
async fn pressure_fold_keeps_recent_tail_and_rolls_one_checkpoint() {
    let dir = TempDir::new().unwrap();
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let summarizer: Arc<dyn Summarizer> = Arc::new(CapturingSummarizer { prompts: prompts.clone(), text: "## Objective\n- fold old failure investigations".into() });
    let mut engine = ContextEngine::new(info(), test_cfg(|_| {}), None, Some(summarizer.clone()), EvidenceStore::new(Some(dir.path().to_path_buf())), None);
    let messages = conversation(8);
    let before = engine.build_provider_messages("SYSTEM SPINE", &messages, &[]);
    let result = engine.prepare("SYSTEM SPINE", &messages, &[], Some(&LastUsageInfo { input_tokens: 2000, cache_hit_rate: 0.1 }), false).await.unwrap();
    assert!(result.ledger.compacted);
    assert!(engine.state.fold_end > 0);
    assert_ne!(messages[engine.state.fold_end].role, "tool");
    assert!(result.ledger.ratio < before.ledger.ratio * 0.6, "compaction must aggressively shrink: {} -> {}", before.ledger.ratio, result.ledger.ratio);
    assert!(result.ledger.tail_tokens <= 550, "recent tail capped near keep budget, got {}", result.ledger.tail_tokens);
    assert_eq!(engine.state.folds.len(), 1, "one rolling checkpoint");
    assert_eq!(result.ledger.counts.folds, 1);
    assert_eq!(result.messages[0].role, "system");
    assert!(result.messages[1].text().starts_with("[chronicle fold_"));
    assert_eq!(result.messages.iter().filter(|m| m.role == "user" && m.text().starts_with("[chronicle")).count(), 1);
    assert_eq!(result.messages[2].role, messages[engine.state.fold_end].role);
    let first_end = engine.state.fold_end;
    // Repeating manual compact with the recent tail already under budget is a no-op.
    let repeat = engine.prepare("SYSTEM SPINE", &messages, &[], None, true).await.unwrap();
    assert!(!repeat.ledger.compacted, "nothing to compact once the tail fits");
    assert_eq!(engine.state.folds.len(), 1);
    assert_eq!(engine.state.fold_end, first_end);
    // New history triggers another compaction: the single checkpoint is rewritten
    // from the existing checkpoint rather than appended as another fold.
    let mut more = messages.clone(); more.extend(conversation(8));
    let second = engine.prepare("SYSTEM SPINE", &more, &[], Some(&LastUsageInfo { input_tokens: 4000, cache_hit_rate: 0.15 }), false).await.unwrap();
    assert!(second.ledger.compacted);
    assert_eq!(engine.state.folds.len(), 1);
    assert!(engine.state.fold_end > first_end);
    assert_eq!(engine.state.folds[0].from, 0);
    assert_eq!(engine.state.folds[0].to, engine.state.fold_end);
    assert_eq!(second.messages.iter().filter(|m| m.role == "user" && m.text().starts_with("[chronicle")).count(), 1);
    assert_eq!(second.ledger.counts.folds, 1);
    // The update prompt carried the previous checkpoint into the summary call.
    let captured = prompts.lock().unwrap();
    assert_eq!(captured.len(), 2, "one summary call per compaction");
    assert!(!captured[0].contains("<existing_checkpoint>"));
    assert!(captured[1].contains("<existing_checkpoint>") && captured[1].contains("fold old failure investigations"), "update prompt missing previous checkpoint: {}", captured[1]);
}

#[tokio::test]
async fn summary_cache_dedups_across_engines_and_fallbacks() {
    let cache_dir = TempDir::new().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let summarizer: Arc<dyn Summarizer> = Arc::new(CountingSummarizer { calls: calls.clone(), text: "Objective: fix failing boundary. Decision: fold threshold. Open: run tests.".into(), fail: false });
    let cache = SummaryCache::new(Some(cache_dir.path().to_path_buf()), 32, 30, true);
    let mut a = ContextEngine::new(info(), test_cfg(|_| {}), Some(cache), Some(summarizer.clone()), EvidenceStore::new(None), None);
    let messages = conversation(8);
    let res_a = a.prepare("SYS", &messages, &[], None, true).await.unwrap();
    assert!(res_a.ledger.compacted);
    let calls_after = calls.load(Ordering::SeqCst);
    assert_eq!(a.state.summary_calls, 1);
    let cache2 = SummaryCache::new(Some(cache_dir.path().to_path_buf()), 32, 30, true);
    let mut b = ContextEngine::new(info(), test_cfg(|_| {}), Some(cache2.clone()), Some(summarizer.clone()), EvidenceStore::new(None), None);
    let res_b = b.prepare("SYS", &messages, &[], None, true).await.unwrap();
    assert!(res_b.ledger.compacted);
    assert_eq!(calls.load(Ordering::SeqCst), calls_after);
    assert_eq!(b.state.summary_calls, 0);
    assert_eq!(b.state.summary_cache_hits, 1);
    assert!(b.state.folds.last().unwrap().cache_hit);
    assert_eq!(cache2.snapshot_stats().disk_hits, 1);
    assert!(std::fs::read_dir(cache_dir.path()).unwrap().flatten().any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json")));
    // extractive fallback and abort
    let failing: Arc<dyn Summarizer> = Arc::new(CountingSummarizer { calls: Arc::new(AtomicUsize::new(0)), text: String::new(), fail: true });
    let mut eng = ContextEngine::new(info(), test_cfg(|_| {}), None, Some(failing), EvidenceStore::new(None), None);
    let res = eng.prepare("SYS", &messages, &[], None, false).await.unwrap();
    assert!(res.ledger.compacted);
    assert_eq!(eng.state.extractive_folds, 1);
    assert_eq!(eng.state.folds[0].mode, "extractive");
    assert!(eng.state.folds[0].summary.starts_with("[local extractive fold"));
    let extractive = extractive_fold(&conversation(2), 2000);
    assert!(extractive.contains("Actions:") && extractive.contains("Files:"));
    // tiny force no-op
    let mut tiny = ContextEngine::new(info(), test_cfg(|_| {}), None, None, EvidenceStore::new(None), None);
    let noop = tiny.prepare("S", &messages[..3], &[], None, true).await.unwrap();
    assert!(!noop.ledger.compacted && tiny.state.folds.is_empty());
    // external truncation recovers stale state
    let mut eng = ContextEngine::new(info(), test_cfg(|_| {}), None, Some(summarizer), EvidenceStore::new(None), None);
    eng.prepare("S", &conversation(8), &[], None, true).await.unwrap();
    assert!(!eng.state.folds.is_empty());
    let shortened = conversation(1);
    let assembled = eng.build_provider_messages("S", &shortened, &[]);
    assert_eq!(eng.state.fold_end, 0);
    assert!(eng.state.folds.is_empty());
    assert_eq!(assembled.messages.len(), 1 + shortened.len());
}

#[test]
fn serialize_and_normalize_bounded() {
    let msgs = conversation(6);
    let (a, trunc) = serialize_for_fold(&msgs, 1200);
    let (b, _) = serialize_for_fold(&msgs, 1200);
    assert_eq!(a, b);
    assert!(trunc);
    assert!(a.chars().count() <= 1200, "serialized summary input exceeded budget: {}", a.chars().count());
    assert!(a.contains("USER:") && a.contains("TOOL RESULT"));
    assert_eq!(normalize_summary("```markdown\nhello summary\n```", 4800), "hello summary");
    assert!(normalize_summary(&"x".repeat(100), 20).chars().count() <= 20);
}

#[test]
fn pi_style_fold_serialization_keeps_every_message_and_caps_tool_results() {
    // Pi serializes every message into the summary request and truncates each
    // tool result in place (2,000 chars) instead of omitting later messages.
    let msgs = conversation(8);
    let (text, truncated) = serialize_for_fold(&msgs, 4000);
    assert!(truncated);
    assert!(text.chars().count() <= 4000, "serialized summary input exceeded budget: {}", text.chars().count());
    assert!(!text.contains("later messages omitted"), "must never drop a suffix of messages: {text}");
    for i in 0..msgs.len() { assert!(text.contains(&format!("[{i}]")), "message {i} was missing from summary input"); }
    let long_tool = vec![Message::tool("call_long", "bash", &"x".repeat(6000))];
    let (one, cut) = serialize_for_fold(&long_tool, 10_000);
    assert!(cut);
    assert!(one.chars().count() <= 2200, "single tool result must stay near Pi's 2000 char cap: {}", one.chars().count());
    assert!(one.contains("[truncated]"));
    let (empty, empty_cut) = serialize_for_fold(&[], 4000);
    assert!(empty.is_empty() && !empty_cut);
}

#[test]
fn core_helpers_glob_and_errors() {
    assert!(glob_to_regex("**/*.js", true).is_match("a.js"));
    assert!(glob_to_regex("**/*.js", true).is_match("src/deep/a.js"));
    assert!(!glob_to_regex("**/*.js", true).is_match("a.ts"));
    assert!(glob_to_regex("src/*.js", true).is_match("src/a.js"));
    assert!(!glob_to_regex("src/*.js", true).is_match("src/deep/a.js"));
    assert!(glob_to_regex("src/**/a.?s", true).is_match("src/x/y/a.js"));
    assert!(glob_to_regex("*.{js,ts}", true).is_match("x.ts"));
    assert!(glob_to_regex("file[0-9].txt", true).is_match("file7.txt"));
    assert!(!glob_to_regex("file[0-9].txt", true).is_match("filex.txt"));
    assert_eq!(normalize_search_glob("*.js"), "**/*.js");
    assert_eq!(normalize_search_glob("src/*.js"), "src/*.js");
    assert_eq!(format_tokens(1_200_000.0), "1.20M");
    assert_eq!(format_tokens(12_340.0), "12.3k");
    assert_eq!(title_from_prompt(&json!("Fix the context engine bug in folds please"), 48), "Fix the context engine bug in folds please");
    let err = HarDeepError::with_code("bad", "CONFIG", 2);
    assert_eq!(err.exit_code, 2);
    let cfg = normalize_config(&json!({}));
    assert!(cfg.providers.is_empty() && cfg.provider.is_empty() && cfg.model.is_empty());
    assert!(resolve_selection(&cfg, None, None, None, None).is_none());
    let cleaned = normalize_config(&json!({"provider":"gone","model":"x","providers":{"kept":{"kind":"gemini","baseUrl":"https://generativelanguage.googleapis.com","models":["gemini-2.5-pro"]}}}));
    assert_eq!(cleaned.provider, "kept");
    assert_eq!(cleaned.model, "gemini-2.5-pro");
}

fn priced_info(echo: &str) -> ModelInfo {
    let mut i = info();
    i.id = "deepseek-flash".into();
    i.context_window = 1_000_000;
    i.max_output = 384_000;
    i.reasoning_echo = echo.into();
    i.pricing = builtin_model_pricing("deepseek-flash");
    i
}

#[test]
fn reasoning_echo_policy_respects_deepseek_tool_requirement() {
    let messages = vec![
        Message::user("first"),
        Message { role: "assistant".into(), content: json!("old answer"), reasoning_content: Some("OLD-MUST-KEEP-WITH-TOOLS".into()), tool_calls: None, tool_call_id: None, name: None , thought_signature: None },
        Message::user("second"),
        Message { role: "assistant".into(), content: json!("new answer"), reasoning_content: Some("RECENT".into()), tool_calls: None, tool_call_id: None, name: None , thought_signature: None },
    ];
    let tools = vec![json!({"type":"function","function":{"name":"read_file","parameters":{"type":"object"}}})];
    let mut tool_engine = ContextEngine::new(priced_info("tool-request"), test_cfg(|_| {}), None, None, EvidenceStore::new(None), None);
    let assembled = tool_engine.build_provider_messages("sys", &messages, &tools);
    let assistant: Vec<&Message> = assembled.messages.iter().filter(|m| m.role == "assistant").collect();
    assert_eq!(assistant[0].reasoning_content.as_deref(), Some("OLD-MUST-KEEP-WITH-TOOLS"));
    assert_eq!(assistant[1].reasoning_content.as_deref(), Some("RECENT"));
    assert_eq!(assembled.ledger.counts.reasoning_messages_dropped, 0);

    let mut plain_engine = ContextEngine::new(priced_info("tool-request"), test_cfg(|_| {}), None, None, EvidenceStore::new(None), None);
    let plain = plain_engine.build_provider_messages("sys", &messages, &[]);
    let assistant: Vec<&Message> = plain.messages.iter().filter(|m| m.role == "assistant").collect();
    assert!(assistant.iter().all(|m| m.reasoning_content.is_none()));
    assert_eq!(plain.ledger.counts.reasoning_messages_dropped, 2);
    assert!(assembled.ledger.outbound_reasoning_tokens > 0);
    assert!(assembled.ledger.reasoning_ratio > 0.0);

    let mut never_engine = ContextEngine::new(priced_info("never"), test_cfg(|_| {}), None, None, EvidenceStore::new(None), None);
    let never = never_engine.build_provider_messages("sys", &messages, &tools);
    assert!(never.messages.iter().filter(|m| m.role == "assistant").all(|m| m.reasoning_content.is_none()));
}

#[test]
fn warm_hold_break_even_uses_deepseek_pricing_and_keeps_legacy_default() {
    let opts = test_cfg(|_| {});
    let bare = warm_hold_threshold(&priced_info("tool-request"), &opts, 0.7, 0);
    assert!(bare > 0.4 && bare < 0.7, "priced threshold {bare}");
    let with_prefix = warm_hold_threshold(&priced_info("tool-request"), &opts, 0.7, 15_000);
    assert!(with_prefix > bare, "preserved prefix makes folding cheaper, so break-even rises: {with_prefix} vs {bare}");
    let unknown = warm_hold_threshold(&info(), &opts, 0.7, 15_000);
    assert!((unknown - 0.35).abs() < 1e-9);
}

#[tokio::test]
async fn prepare_reports_break_even_threshold_for_priced_model() {
    let mut i = info();
    i.pricing = builtin_model_pricing("deepseek-flash");
    i.context_window = 1_000_000; i.max_output = 384_000;
    let summarizer: Arc<dyn Summarizer> = Arc::new(CountingSummarizer { calls: Arc::new(AtomicUsize::new(0)), text: "Objective: priced summary with enough detail.".into(), fail: false });
    let mut engine = ContextEngine::new(i, test_cfg(|c| { c.compact_at = 0.001; c.critical_at = 0.002; c.target = 0.0005; }), None, Some(summarizer), EvidenceStore::new(None), None);
    let res = engine.prepare("SYS", &conversation(2), &[], Some(&LastUsageInfo { input_tokens: 1000, cache_hit_rate: 0.9 }), false).await.unwrap();
    let threshold = res.ledger.fold_breakeven_hit.expect("break-even threshold");
    assert!(threshold >= 0.05 && threshold <= 0.95);
}


#[test]
fn safe_max_tokens_stays_inside_window() {
    let cap = safe_max_tokens(1_000_000, 384_000, 688_000);
    assert!(cap < 384_000, "cap {cap}");
    assert!(688_000 + cap as usize <= 1_000_000, "prompt + output fits window");
    assert_eq!(safe_max_tokens(1_000_000, 384_000, 10_000), 384_000);
    assert_eq!(safe_max_tokens(4000, 800, 1000), 800);
}

#[test]
fn online_token_calibration_rescales_estimates_from_real_usage() {
    let mut engine = ContextEngine::new(info(), test_cfg(|_| {}), None, None, EvidenceStore::new(None), None);
    let system = "You are a careful coding agent. Keep changes minimal and verify them.";
    let msgs = vec![Message::user(&"hello world, 上下文校准 ".repeat(60))];
    let tools: Vec<serde_json::Value> = vec![];
    let base = engine.build_provider_messages(system, &msgs, &tools).ledger;
    assert_eq!(base.token_scale, None);
    assert_eq!(base.token_scale_samples, None);
    // Provider tokenizer counts 50% more tokens than the heuristic for this prompt.
    let actual = (base.used_tokens as f64 * 1.5).round() as u64;
    assert!(engine.observe_prompt_tokens(actual, base.used_tokens));
    assert_eq!(engine.state.token_scale_samples, 1);
    let s1 = engine.state.token_scale;
    assert!((s1 - 1.5).abs() < 1e-2, "first sample adopted directly, got {s1}");
    let scaled = engine.build_provider_messages(system, &msgs, &tools).ledger;
    assert_eq!(scaled.used_tokens, (base.used_tokens as f64 * s1).round() as usize);
    assert!(scaled.ratio > base.ratio);
    assert_eq!(scaled.token_scale, Some(s1));
    assert_eq!(scaled.token_scale_samples, Some(1));
    // Second sample: residual 1.2 => observed ~1.8, EMA moves 35% toward it.
    let actual2 = (scaled.used_tokens as f64 * 1.2).round() as u64;
    assert!(engine.observe_prompt_tokens(actual2, scaled.used_tokens));
    let observed2 = s1 * (actual2 as f64 / scaled.used_tokens as f64);
    let expect = s1 * 0.65 + observed2 * 0.35;
    assert!((engine.state.token_scale - expect).abs() < 1e-9, "got {} expected {expect}", engine.state.token_scale);
    assert!((engine.state.token_scale - 1.6).abs() < 2e-2, "got {}", engine.state.token_scale);
    // Implausible readings are ignored rather than poisoning the factor.
    assert!(!engine.observe_prompt_tokens(0, scaled.used_tokens));
    assert!(!engine.observe_prompt_tokens(999_999, scaled.used_tokens));
    assert_eq!(engine.state.token_scale_samples, 2);
    // Factor persists in the context state file and defaults to 1.0 for old files.
    let saved = serde_json::to_value(engine.snapshot_state()).unwrap();
    assert_eq!(saved["tokenScaleSamples"], 2);
    let back: ContextState = serde_json::from_value(saved).unwrap();
    assert!((back.token_scale - engine.state.token_scale).abs() < 1e-9);
    let old: ContextState = serde_json::from_value(json!({"version": 1})).unwrap();
    assert_eq!(old.token_scale, 1.0);
    assert_eq!(old.token_scale_samples, 0);
}

#[tokio::test]
async fn manual_compact_on_large_window_keeps_only_small_recent_tail() {
    let mut large = info();
    large.context_window = 1_000_000;
    large.max_output = 200_000; // reserve clamps to 20% => 800k usable
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let summarizer: Arc<dyn Summarizer> = Arc::new(CapturingSummarizer { prompts: prompts.clone(), text: "## Objective\n- compact a long session".into() });
    let mut engine = ContextEngine::new(large, test_cfg(|c| { c.compact_at = 0.68; c.critical_at = 0.86; c.fold_min_messages = 4; }), None, Some(summarizer), EvidenceStore::new(None), None);
    let messages = conversation(140);
    let before = engine.build_provider_messages("SYS", &messages, &[]);
    assert!(before.ledger.ratio < 0.68, "test input should be well below the auto threshold: {}", before.ledger.ratio);
    assert!(before.ledger.tail_tokens > 30_000, "test input tail: {}", before.ledger.tail_tokens);
    let after = engine.prepare("SYS", &messages, &[], None, true).await.unwrap();
    assert!(after.ledger.compacted, "manual compact must run below the auto threshold");
    assert!(after.ledger.tail_tokens <= 15_000, "manual compact keeps the recent tail near the 15k cap, got {}", after.ledger.tail_tokens);
    assert!(after.ledger.used_tokens * 2 < before.ledger.used_tokens, "manual compact must aggressively shrink: {} -> {}", before.ledger.used_tokens, after.ledger.used_tokens);
    assert_eq!(engine.state.folds.len(), 1, "one rolling checkpoint");
    let tail = &after.ledger;
    assert!(tail.saved_tokens > before.ledger.saved_tokens);
    // Like OpenCode's manual session.compact, a second click folds the remaining
    // older exchanges into the same checkpoint while keeping the latest exchange.
    let calls = prompts.lock().unwrap().len();
    let again = engine.prepare("SYS", &messages, &[], None, true).await.unwrap();
    assert!(again.ledger.compacted, "manual compact keeps folding older exchanges");
    assert_eq!(engine.state.folds.len(), 1, "still one rolling checkpoint");
    assert!(again.ledger.tail_tokens < after.ledger.tail_tokens);
    assert_eq!(prompts.lock().unwrap().len(), calls + 1);
    // Once only the latest user exchange remains there is nothing to compact.
    let third = engine.prepare("SYS", &messages, &[], None, true).await.unwrap();
    assert!(!third.ledger.compacted);
    assert_eq!(prompts.lock().unwrap().len(), calls + 1);
    assert_eq!(engine.state.folds.len(), 1);
}

#[tokio::test]
async fn manual_compact_on_short_multi_turn_keeps_latest_exchange_only() {
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let summarizer: Arc<dyn Summarizer> = Arc::new(CapturingSummarizer { prompts: prompts.clone(), text: "## Objective\n- compact two short turns".into() });
    let mut engine = ContextEngine::new(info(), test_cfg(|_| {}), None, Some(summarizer.clone()), EvidenceStore::new(None), None);
    let messages = conversation(2);
    let before = engine.build_provider_messages("SYS", &messages, &[]);
    assert!(before.ledger.tail_tokens < OPENCODE_KEEP_RECENT_TOKENS, "test input should fit entirely inside the 15k keep budget");
    let after = engine.prepare("SYS", &messages, &[], None, true).await.unwrap();
    assert!(after.ledger.compacted, "manual compact must compact older turns even under the 15k keep budget");
    assert_eq!(engine.state.folds.len(), 1);
    let cut = engine.state.fold_end;
    assert_eq!(messages[cut].role, "user", "kept tail starts at the latest user exchange");
    assert_eq!(messages[cut..].iter().filter(|m| m.role == "user").count(), 1);
    // A single exchange has nothing older to compact, matching OpenCode's
    // "Nothing to compact yet" behavior.
    let mut one = ContextEngine::new(info(), test_cfg(|_| {}), None, Some(summarizer.clone()), EvidenceStore::new(None), None);
    let single = conversation(1);
    let noop = one.prepare("SYS", &single, &[], None, true).await.unwrap();
    assert!(!noop.ledger.compacted && one.state.folds.is_empty());
}


#[test]
fn default_auto_compact_threshold_is_800k_tokens_and_caps_to_window() {
    let cfg = ContextConfig::default();
    assert_eq!(cfg.compact_at_tokens, 800_000);
    let norm = normalize_config(&json!({}));
    assert_eq!(norm.context.compact_at_tokens, 800_000);
    // 1M window with 200k reserve has 800k usable input: trigger at 800k tokens.
    let mut large = info();
    large.context_window = 1_000_000;
    large.max_output = 200_000;
    let mut engine = ContextEngine::new(large, cfg.clone(), None, None, EvidenceStore::new(None), None);
    let ledger = engine.build_provider_messages("SYS", &conversation(1), &[]).ledger;
    assert!((ledger.thresholds.compact_at - 1.0).abs() < 1e-9, "ratio {}", ledger.thresholds.compact_at);
    assert_eq!((ledger.thresholds.compact_at * ledger.usable as f64).round() as u64, 800_000);
    // Small windows cap the token threshold to 80% of the model window.
    let mut small = info();
    small.context_window = 10_000;
    small.max_output = 400; // reserve clamps to 4% = 400 -> usable 9600
    let mut engine = ContextEngine::new(small, cfg, None, None, EvidenceStore::new(None), None);
    let ledger = engine.build_provider_messages("SYS", &conversation(1), &[]).ledger;
    let threshold_tokens = (ledger.thresholds.compact_at * ledger.usable as f64).round() as u64;
    assert_eq!(threshold_tokens, 8_000, "80% of a 10k window");
}

#[tokio::test]
async fn oversized_user_and_assistant_messages_are_capsuled_into_evidence() {
    let dir = TempDir::new().unwrap();
    let store = EvidenceStore::new(Some(dir.path().to_path_buf()));
    let mut engine = ContextEngine::new(info(), test_cfg(|_| {}), None, None, store.clone(), None);
    let huge_user = format!("{}TAIL-MARKER-USER", "A".repeat(12_000));
    let huge_assistant = format!("{}TAIL-MARKER-ASSISTANT", "B".repeat(12_000));
    let messages = vec![Message::user(&huge_user), Message::new("assistant", json!(huge_assistant))];
    let assembled = engine.prepare("SYS", &messages, &[], None, false).await.unwrap();
    assert_eq!(assembled.ledger.counts.capsules, 2, "both oversized messages should be capped");
    let user_out = assembled.messages.iter().find(|m| m.role == "user").unwrap().text();
    let assistant_out = assembled.messages.iter().find(|m| m.role == "assistant").unwrap().text();
    for (out, marker, full, role) in [(user_out, "TAIL-MARKER-USER", &huge_user, "user_message"), (assistant_out, "TAIL-MARKER-ASSISTANT", &huge_assistant, "assistant_message")] {
        assert!(out.contains("message truncated from"), "{out}");
        assert!(out.contains(marker), "tail preserved: {out}");
        assert!(out.contains("evidence_recall"), "{out}");
        let id = EvidenceStore::id_for(full);
        assert_eq!(store.get(&id).as_deref(), Some(full.as_str()), "full {role} text must be recoverable from evidence");
        assert!(store.get(&id).unwrap().contains(&marker));
    }
}

#[test]
fn keep_cut_handles_newest_message_larger_than_budget() {
    let huge = "X".repeat(50_000);
    let msgs = vec![Message::user("old question"), Message::new("assistant", json!("old answer")), Message::user(&huge)];
    let tokens = vec![50usize, 50, 20_000];
    assert_eq!(choose_opencode_keep_cut(&msgs, 0, &tokens, 1000), Some(2), "fold older history, keep capped newest message");
    let short = vec![Message::user("only one message")];
    assert_eq!(choose_opencode_keep_cut(&short, 0, &[50], 1000), None);
}

#[tokio::test]
async fn recover_overflow_forces_compaction_and_keeps_newest_turn() {
    let mut engine = ContextEngine::new(info(), test_cfg(|_| {}), None, None, EvidenceStore::new(None), None);
    let messages = conversation(6);
    let newest_text = messages.last().unwrap().text();
    let assembled = engine.recover_overflow("SYS", &messages, &[]).await.unwrap();
    assert!(assembled.ledger.compacted, "recovery marks the ledger compacted");
    assert!(!engine.state.folds.is_empty(), "overflow recovery should produce a fold chronicle");
    assert!(!assembled.messages.is_empty());
    assert!(assembled.messages.last().unwrap().text().contains(&newest_text[..newest_text.len().min(40)]), "newest reply stays in the kept tail");
    assert!(assembled.messages.len() < messages.len(), "older history must be folded away");
}
