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

#[tokio::main]
async fn main() {
    let home = tmp("hardeep-demo-home");
    let cwd = tmp("hardeep-demo-ws");
    let cfg = json!({
        "provider": "deepseek", "model": "deepseek-v4-pro", "reasoningEffort": "high", "mode": "auto-edit", "theme": "abyss", "toolPack": "core",
        "models": {"deepseek-v4-pro": {"label": "DeepSeek V4 Pro", "contextWindow": 1000000, "maxOutput": 65536, "reasoning": true, "supportsEffort": true, "defaultEffort": "max", "efforts": ["low", "high", "max"]}},
        "providers": {"deepseek": {"kind": "deepseek", "label": "DeepSeek official", "baseUrl": "https://api.deepseek.com", "enabled": true, "models": ["deepseek-v4-pro", "deepseek-flash"], "modelMeta": {}}}
    });
    fs::write(home.join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
    fs::write(home.join("auth.json"), json!({"providers":{"deepseek":{"apiKey":"demo-key-not-used"}}}).to_string()).unwrap();
    let host = Host::create(HostOptions { cwd: Some(cwd.clone()), home: Some(home.clone()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let init_launch = TuiInit { skip_launch: false, cols: 108, rows: 32, color_mode: Some("truecolor".into()), clock_text: Some("19:42".into()), now_ms: Some(1_785_000_000_000), ..Default::default() };
    let mut launch = TuiApp::create(host.clone(), TuiLaunchOptions::default(), init_launch).await.unwrap();
    let mut frames: Vec<String> = Vec::new();
    // Launch screen with a typed prompt growing across a few frames.
    for (i, s) in ["", "Run the parser tests and explain the failure.", "Fix the fold cut and verify."].iter().enumerate() {
        launch.input = s.to_string(); launch.cursor = s.chars().count();
        for _ in 0..3 { frames.push(launch.snapshot_ansi(108, 32, "truecolor")); }
        let _ = i;
    }
    drop(launch);
    let host2 = Host::create(HostOptions { cwd: Some(cwd.clone()), home: Some(home.clone()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let init = TuiInit { skip_launch: true, cols: 108, rows: 32, color_mode: Some("truecolor".into()), clock_text: Some("19:42".into()), now_ms: Some(1_785_000_000_000), ..Default::default() };
    let mut app = TuiApp::create(host2.clone(), TuiLaunchOptions::default(), init).await.unwrap();
    app.title = "Harden fold boundary".into(); app.title_auto = false;
    app.selection = host2.selection();
    for _ in 0..5 { frames.push(app.snapshot_ansi(108, 32, "truecolor")); }
    app.transcript.push(Block::User { text: "Run the parser tests and explain the failure.".into(), clock: Some("19:38".into()), images: 0 });
    app.transcript.push(Block::Tool { id: "r1".into(), name: "read_file".into(), args_summary: "src/context.rs:430-455".into(), output: (430..=455).map(|i| format!("{i}│ {}", match i { 441 => "pub fn choose_fold_cut(messages: &[Message], start: usize, tokens: &[usize], tail_budget: usize, min_messages: usize) -> Option<usize> {", 443 => "    if messages.get(start + local).map(|m| m.role.as_str()) == Some(\"tool\") { continue; }", 444 => "    if suffix[local] <= tail_budget { return Some(start + local); }", _ => "    // balanced boundary scan" })).collect::<Vec<_>>().join("\n"), status: "done".into(), duration_ms: Some(3), started_at: 0, expanded: false });
    app.transcript.push(Block::Assistant { text: "The fold boundary test fails because the cut lands **between** an assistant tool call and its result. `choose_fold_cut` lets a retained tail start on a tool result, leaving an unanswered call at the edge.\n\n- Reproduced in `tests/context.rs`\n- Next: guard the fold cut and rerun the focused suite".into(), reasoning: "I should reproduce the failing parser test, read the boundary function and then patch the smallest guard that keeps tool pairs together.".into(), latency_ms: Some(2810), ttft_ms: Some(640), usage: Some(AssistantUsage { input_tokens: 21_400, output_tokens: 310, reasoning_tokens: 0, cache_hit_rate: 0.97 }), resumed: false });
    app.ledger = Some(Ledger { window: 1_000_000, usable: 934_464, reserve: 65_536, system_tokens: 2_100, tool_tokens: 1_400, fold_tokens: 1_100, tail_tokens: 313_958, used_tokens: 318_558, raw_used_tokens: 409_958, saved_tokens: 91_400, ratio: 318_558.0 / 934_464.0, thresholds: LedgerThresholds { compact_at: 0.68, critical_at: 0.86, target: 0.32, defer_growth: 0.08, cache_aware: true }, ..Default::default() });
    for _ in 0..4 { frames.push(app.snapshot_ansi(108, 32, "truecolor")); }
    // Composer typing
    let prompt = "Fix the fold cut, add a regression test, and verify.";
    for chunk in prompt.as_bytes().chunks(8) {
        let piece = std::str::from_utf8(chunk).unwrap_or("");
        app.insert_input(piece);
        frames.push(app.snapshot_ansi(108, 32, "truecolor"));
    }
    app.clear_input();
    app.transcript.push(Block::User { text: prompt.into(), clock: Some("19:42".into()), images: 0 });
    app.transcript.push(Block::Notice { tone: "accent".into(), text: "folded 118 old messages → chronicle fold_02 (summary · cache hit · prefix preserved)".into() });
    app.ledger = Some(Ledger { window: 1_000_000, usable: 934_464, reserve: 65_536, system_tokens: 2_100, tool_tokens: 1_400, fold_tokens: 2_100, tail_tokens: 426_300, used_tokens: 431_900, raw_used_tokens: 613_700, saved_tokens: 181_800, ratio: 431_900.0 / 934_464.0, thresholds: LedgerThresholds { compact_at: 0.68, critical_at: 0.86, target: 0.32, defer_growth: 0.08, cache_aware: true }, ..Default::default() });
    for _ in 0..3 { frames.push(app.snapshot_ansi(108, 32, "truecolor")); }
    // Streaming reasoning
    let reasoning = "I should inspect choose_fold_cut and the boundary assertion first. The warm-prefix hold kept folding cheap; now I need the smallest guard that never splits an assistant tool call from its result.";
    app.streaming = Some(Streaming { text: String::new(), reasoning: String::new(), started_at: 0 });
    for i in 1..=12 { app.streaming.as_mut().unwrap().reasoning = reasoning.chars().take(reasoning.chars().count() * i / 12).collect(); app.tick_count += 1; frames.push(app.snapshot_ansi(108, 32, "truecolor")); }
    app.streaming = None;
    // Tool running
    app.transcript.push(Block::Tool { id: "b1".into(), name: "bash".into(), args_summary: "$ cargo test --test context".into(), output: String::new(), status: "running".into(), duration_ms: None, started_at: app.now_ms().saturating_sub(1200), expanded: false });
    for _ in 0..4 { app.tick_count += 1; frames.push(app.snapshot_ansi(108, 32, "truecolor")); }
    if let Some(Block::Tool { output, status, duration_ms, .. }) = app.transcript.last_mut() { *output = "running 46 tests\ntest fold_cut_respects_tool_pairs ... ok\ntest append_only_chronicles ... ok\n\ntest result: ok. 46 passed; 0 failed\n[exit 0 · 1.4s · sandbox seatbelt · network off]".into(); *status = "done".into(); *duration_ms = Some(1_400); }
    frames.push(app.snapshot_ansi(108, 32, "truecolor"));
    // Final streaming + block
    let final_text = "The boundary guard now rejects any cut that would leave a tool result at the head of the retained tail:\n\n- `choose_fold_cut` skips candidates whose role is `tool`\n- Added a regression test for split tool pairs\n- `cargo test --test context` passes: 46 tests, 0 failures\n\nFolding only ran once the warm-prefix hold was exceeded, so earlier chronicles stayed byte-identical and the shared prefix remains cached.";
    app.streaming = Some(Streaming { text: String::new(), reasoning: "The guard passes the focused suite. The cache-aware hold is still intact, so report the change, the verification, and why the shared prefix survived.".into(), started_at: 0 });
    for i in 1..=16 { app.streaming.as_mut().unwrap().text = final_text.chars().take(final_text.chars().count() * i / 16).collect(); app.tick_count += 1; frames.push(app.snapshot_ansi(108, 32, "truecolor")); }
    app.streaming = None;
    app.transcript.push(Block::Assistant { text: final_text.into(), reasoning: "The guard passes the focused suite. The cache-aware hold is still intact, so report the change, the verification, and why the shared prefix survived.".into(), latency_ms: Some(3120), ttft_ms: Some(620), usage: Some(AssistantUsage { input_tokens: 12_600, output_tokens: 288, reasoning_tokens: 0, cache_hit_rate: 0.98 }), resumed: false });
    for _ in 0..5 { frames.push(app.snapshot_ansi(108, 32, "truecolor")); }
    // Context overlay
    let overlay_lines = hardeep::commands::format_ledger_public(app.ledger.as_ref().unwrap()).lines().map(String::from).collect();
    app.overlay = Some(Overlay::Text { title: "CONTEXT TIDE".into(), lines: overlay_lines, scroll: 0 });
    for _ in 0..10 { frames.push(app.snapshot_ansi(108, 32, "truecolor")); }
    println!("{}", serde_json::to_string(&frames).unwrap());
    host.shutdown().await; host2.shutdown().await;
    let _ = fs::remove_dir_all(&home); let _ = fs::remove_dir_all(&cwd);
}
