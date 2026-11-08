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
