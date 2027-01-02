//! Dev-only helper: emits real TUI snapshots (ANSI truecolor, JSON map) for
//! the per-release GIF renderer. Every frame is rendered by the real Rust TuiApp.
use hardeep::commands::TuiLaunchOptions;
use hardeep::context::*;
use hardeep::host::*;
use hardeep::tui::*;
use hardeep::update::UpdateInfo;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn tmp(prefix: &str) -> PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn config_json() -> Value {
    json!({
        "provider": "deepseek", "model": "deepseek-v4-pro", "reasoningEffort": "high",
        "mode": "auto-edit", "theme": "abyss", "toolPack": "all",
        "models": {
            "deepseek-v4-pro": {"label": "DeepSeek V4 Pro", "contextWindow": 1000000, "maxOutput": 65536, "reasoning": true, "supportsEffort": true, "defaultEffort": "max", "efforts": ["low", "high", "max"]},
            "deepseek-flash": {"label": "DeepSeek Flash", "contextWindow": 384000, "maxOutput": 65536, "reasoning": true, "supportsEffort": true, "defaultEffort": "high", "efforts": ["low", "high"]}
        },
        "providers": {
            "deepseek": {"kind": "deepseek", "label": "DeepSeek official", "baseUrl": "https://api.deepseek.com", "enabled": true, "models": ["deepseek-v4-pro", "deepseek-flash"], "modelMeta": {}},
            "gateway": {"kind": "openai-compatible", "label": "Local gateway", "baseUrl": "http://127.0.0.1:8787/v1", "enabled": true, "models": ["deepseek-v4-pro"], "modelMeta": {}}
        }
    })
}

struct Env {
    home: PathBuf,
    cwd: PathBuf,
}

async fn make_app(env: &Env, trusted: bool, skip_launch: bool, initial: Option<ScreenKind>, theme: &str) -> TuiApp {
    let mut cfg = config_json();
    cfg["theme"] = json!(theme);
    fs::write(env.home.join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
    fs::write(env.home.join("auth.json"), json!({"providers":{"deepseek":{"apiKey":"demo-key-not-used"}}}).to_string()).unwrap();
    let host = Host::create(HostOptions {
        cwd: Some(env.cwd.clone()), home: Some(env.home.clone()), trusted: Some(trusted),
        env: Some(BTreeMap::new()), ..Default::default()
    }).await.unwrap();
    let init = TuiInit {
        skip_launch, initial_screen: initial, cols: 108, rows: 32,
        color_mode: Some("truecolor".into()), clock_text: Some("19:42".into()),
        now_ms: Some(1_785_000_000_000), ..Default::default()
    };
    TuiApp::create(host, TuiLaunchOptions::default(), init).await.unwrap()
}

fn shot(app: &TuiApp) -> String { app.snapshot_ansi(108, 32, "truecolor") }
fn push(app: &TuiApp, frames: &mut Vec<String>, n: usize) { for _ in 0..n { frames.push(shot(app)); } }

fn ledger(used: usize, window: u64, warm: bool) -> Ledger {
    let usable = window - 65_536;
    Ledger {
        window, usable, reserve: 65_536,
        system_tokens: 2_100, tool_tokens: 1_400, fold_tokens: if warm { 2_100 } else { 1_100 },
        tail_tokens: used.saturating_sub(5_600), raw_tail_tokens: used.saturating_sub(4_500),
        raw_fold_tokens: 9_200, used_tokens: used, raw_used_tokens: used + 91_400,
        raw_tokens: used + 91_400, saved_tokens: 91_400, ratio: used as f64 / usable as f64,
        raw_ratio: (used + 91_400) as f64 / usable as f64, remaining_tokens: (usable as usize).saturating_sub(used),
        watermark: if used as f64 / usable as f64 > 0.86 { "critical".into() } else if used as f64 / usable as f64 > 0.68 { "compact".into() } else { "healthy".into() },
        thresholds: LedgerThresholds { compact_at: 0.68, critical_at: 0.86, target: 0.32, defer_growth: 0.08, cache_aware: true },
        counts: LedgerCounts { raw_messages: 46, outbound_messages: 22, folded_messages: 24, folds: 2, capsules: 3, deduped: 4, reasoning_messages_dropped: 12 },
        savings: LedgerSavings { capsules: 1_900, deduped: 3_400, reasoning_dropped: 12_100, folded: 74_000 },
        folds: vec![
            FoldInfo { id: "fold_01".into(), kind: "chronicle".into(), from: 2, to: 12, cache_hit: true, mode: "extractive".into(), tokens: 1_100 },
            FoldInfo { id: "fold_02".into(), kind: "chronicle".into(), from: 12, to: 26, cache_hit: true, mode: "summary".into(), tokens: 2_100 },
        ],
        cache_hit_rate: Some(0.97), prefix_hash: Some("9f2c4e81".into()), stable_prefix_hash: Some("9f2c4e81".into()),
        last_request_cost_usd: Some(0.004812), last_cache_saved_usd: Some(0.0217), pricing_period: Some("off-peak".into()),
        outbound_reasoning_tokens: 640, reasoning_ratio: 0.18,
        ..Default::default()
    }
}

fn seed_transcript(app: &mut TuiApp, markdown: bool) {
    app.title = "Harden fold boundary".into();
    app.title_auto = false;
    app.transcript.push(Block::User { text: "Run the parser tests and explain the failure.".into(), clock: Some("19:38".into()), images: 0 });
    app.transcript.push(Block::Tool {
        id: "r1".into(), name: "read_file".into(), args_summary: "src/context.rs:430-455".into(),
        output: (430..=442).map(|i| format!("{i}│ {}", match i {
            441 => "pub fn choose_fold_cut(messages: &[Message], start: usize, tail_budget: usize) -> Option<usize> {",
            442 => "    if messages.get(start).map(|m| m.role.as_str()) == Some(\"tool\") { return None; }",
            _ => "    // balanced boundary scan",
        })).collect::<Vec<_>>().join("\n"),
        status: "done".into(), duration_ms: Some(3), started_at: 0, expanded: false,
    });
    let text = if markdown {
        "The fold boundary fails because the cut lands **between** an assistant tool call and its result.\n\n- `choose_fold_cut` now skips a retained tail starting on `tool`\n- Added a regression test for split tool pairs\n- `cargo test --test context` passes: 46 tests, 0 failures\n\n| stage | tokens | cache |\n| --- | ---: | --- |\n| spine | 2,100 | hit |\n| folds | 3,200 | hit |\n| tail | 313,958 | warm |\n\n```rust\nif messages.get(start).map(|m| m.role.as_str()) == Some(\"tool\") { return None; }\n```"
    } else {
        "The boundary guard now rejects any cut that would leave a tool result at the head of the retained tail. Folding only ran once the warm-prefix hold was exceeded, so earlier chronicles stayed byte-identical and the shared prefix remains cached."
    };
    app.transcript.push(Block::Assistant {
        text: text.into(),
        reasoning: "I should reproduce the failing parser test, read the boundary function and then patch the smallest guard that keeps tool pairs together.".into(),
        latency_ms: Some(2810), ttft_ms: Some(640),
        usage: Some(AssistantUsage { input_tokens: 21_400, output_tokens: 310, reasoning_tokens: 0, cache_hit_rate: 0.97 }),
        resumed: false,
    });
}

fn deposit_basic(app: &mut TuiApp, ratio_used: usize) {
    app.ledger = Some(ledger(ratio_used, 1_000_000, true));
}

async fn scenarios(env: &Env) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();

    // v0.1.0 · launch screen + HAR⋆DEEP wordmark and composer
    {
        let mut app = make_app(env, true, false, None, "abyss").await;
        let mut f = Vec::new();
        push(&app, &mut f, 3);
        for (s, n) in [("Run the parser tests", 3), ("Run the parser tests and explain the failure.", 3), ("Fix the fold cut and verify.", 3)] {
            app.input = s.into(); app.cursor = s.chars().count(); push(&app, &mut f, n);
        }
        out.insert("v0.1.0".into(), f);
    }

    // v0.1.1 · trust gate + read-only mode choice
    {
        let mut app = make_app(env, false, false, Some(ScreenKind::Trust), "abyss").await;
        let mut f = Vec::new();
        app.onboarding.trust_index = 0; push(&app, &mut f, 4);
        app.onboarding.trust_index = 1; push(&app, &mut f, 5);
        app.onboarding.trust_index = 0; push(&app, &mut f, 4);
        out.insert("v0.1.1".into(), f);
    }

    // v0.1.2 · composer caret and typing
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        app.title = "Harden fold boundary".into(); app.title_auto = false;
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        let prompt = "Fix the fold cut, add a regression test, and verify.";
        for chunk in prompt.as_bytes().chunks(9) {
            app.insert_input(std::str::from_utf8(chunk).unwrap_or(""));
            let base = 1_785_000_000_000u64;
            app.now_ms_override = Some(base + (f.len() as u64 % 2) * INPUT_BLINK_MS);
            push(&app, &mut f, 2);
        }
        app.clear_input();
        app.now_ms_override = Some(1_785_000_000_000);
        push(&app, &mut f, 3);
        out.insert("v0.1.2".into(), f);
    }

    // v0.1.3 · tool rows with running spinner and output
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        app.title = "Harden fold boundary".into(); app.title_auto = false;
        app.transcript.push(Block::User { text: "Run the parser tests and explain the failure.".into(), clock: Some("19:38".into()), images: 0 });
        app.transcript.push(Block::Tool { id: "r1".into(), name: "read_file".into(), args_summary: "src/context.rs:430-455".into(), output: "441│ pub fn choose_fold_cut(...)".into(), status: "done".into(), duration_ms: Some(3), started_at: 0, expanded: false });
        app.transcript.push(Block::Tool { id: "b1".into(), name: "bash".into(), args_summary: "$ cargo test --test context".into(), output: String::new(), status: "running".into(), duration_ms: None, started_at: app.now_ms().saturating_sub(900), expanded: false });
        for _ in 0..6 { app.tick_count += 1; push(&app, &mut f, 2); }
        if let Some(Block::Tool { output, status, duration_ms, .. }) = app.transcript.last_mut() {
            *output = "running 46 tests\ntest fold_cut_respects_tool_pairs ... ok\ntest append_only_chronicles ... ok\n\ntest result: ok. 46 passed; 0 failed\n[exit 0 · 1.4s · sandbox seatbelt]".into();
            *status = "done".into(); *duration_ms = Some(1_400);
        }
        push(&app, &mut f, 5);
        out.insert("v0.1.3".into(), f);
    }

    // v0.2.0 · approval modal and permission options
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false);
        app.transcript.push(Block::Tool { id: "b1".into(), name: "bash".into(), args_summary: "$ cargo test --test context".into(), output: String::new(), status: "running".into(), duration_ms: None, started_at: app.now_ms(), expanded: false });
        app.approvals.push_back(ApprovalPrompt {
            id: 1, tool: "bash".into(), risk: "execute".into(),
            reason: "runs a workspace command with network off".into(),
            target: "cargo test --test context".into(),
            args: json!({"command": "cargo test --test context"}), index: 0,
        });
        for idx in [0usize, 1, 2, 3, 0, 1] {
            if let Some(p) = app.approvals.front_mut() { p.index = idx; }
            push(&app, &mut f, 2);
        }
        out.insert("v0.2.0".into(), f);
    }

    // v0.2.2 · session bar, title and + New session / Tree buttons
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        push(&app, &mut f, 4);
        app.title = "Fix fold cut boundary".into();
        push(&app, &mut f, 3);
        app.title = "New session".into(); app.title_auto = true; app.transcript.clear(); app.ledger = None;
        push(&app, &mut f, 5);
        app.title = "Harden fold boundary".into(); app.title_auto = false;
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        push(&app, &mut f, 4);
        out.insert("v0.2.2".into(), f);
    }

    // v0.2.5 · slash-command palette
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        for q in ["/", "/c", "/co", "/con", "/context", "/m", "/mo", "/model"] {
            app.clear_input(); app.insert_input(q);
            push(&app, &mut f, 2);
        }
        out.insert("v0.2.5".into(), f);
    }

    // v0.3.1 · cell-buffer renderer and built-in palettes
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        app.transcript.push(Block::Notice { tone: "accent".into(), text: "palette: abyss · truecolor cell buffer".into() });
        for theme in ["abyss", "dawn", "kelp", "mono", "abyss"] {
            app.theme_name = theme.into();
            if let Some(Block::Notice { text, .. }) = app.transcript.last_mut() { *text = format!("palette: {theme} · truecolor cell buffer"); }
            push(&app, &mut f, 3);
        }
        out.insert("v0.3.1".into(), f);
    }

    // v0.3.5 · markdown transcript: lists, table, code block
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, true); deposit_basic(&mut app, 318_000);
        push(&app, &mut f, 6);
        app.scroll = 4; push(&app, &mut f, 5);
        app.scroll = 0; push(&app, &mut f, 4);
        out.insert("v0.3.5".into(), f);
    }

    // v0.4.0 · full transcript with assistant stats and status bar
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        app.title = "Harden fold boundary".into(); app.title_auto = false;
        app.transcript.push(Block::User { text: "Run the parser tests and explain the failure.".into(), clock: Some("19:38".into()), images: 0 });
        app.transcript.push(Block::Tool { id: "r1".into(), name: "read_file".into(), args_summary: "src/context.rs:430-455".into(), output: String::new(), status: "done".into(), duration_ms: Some(3), started_at: 0, expanded: false });
        app.transcript.push(Block::Assistant {
            text: "The boundary guard now rejects any cut that would leave a tool result at the head of the retained tail. Folding only ran once the warm-prefix hold was exceeded, so earlier chronicles stayed byte-identical and the shared prefix remains cached.".into(),
            reasoning: "I should inspect the boundary function and patch the smallest guard.".into(),
            latency_ms: Some(2810), ttft_ms: Some(640),
            usage: Some(AssistantUsage { input_tokens: 21_400, output_tokens: 310, reasoning_tokens: 0, cache_hit_rate: 0.97 }), resumed: false,
        });
        app.ledger = Some(ledger(318_000, 1_000_000, true));
        push(&app, &mut f, 5);
        app.mode = "full-auto".into(); push(&app, &mut f, 3);
        app.mode = "plan".into(); push(&app, &mut f, 3);
        app.mode = "auto-edit".into(); push(&app, &mut f, 3);
        out.insert("v0.4.0".into(), f);
    }

    // v0.4.2 · conversation tree top bar + modal jump list
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        app.transcript.push(Block::User { text: "Add a regression test for split tool pairs.".into(), clock: Some("19:44".into()), images: 0 });
        app.transcript.push(Block::Assistant { text: "Added the test and reran the focused suite.".into(), reasoning: String::new(), latency_ms: Some(1800), ttft_ms: Some(500), usage: Some(AssistantUsage { input_tokens: 12_600, output_tokens: 288, reasoning_tokens: 0, cache_hit_rate: 0.98 }), resumed: false });
        push(&app, &mut f, 4);
        app.open_tree_overlay();
        for idx in [0usize, 1, 2, 3, 4] {
            if let Some(Overlay::Tree { index, .. }) = app.overlay.as_mut() { *index = idx; }
            push(&app, &mut f, 2);
        }
        out.insert("v0.4.2".into(), f);
    }

    // v0.5.0 · block context progress bar in the status line
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false);
        for used in [218_000usize, 412_000, 598_000, 724_000, 812_000, 461_000] {
            app.ledger = Some(ledger(used, 1_000_000, true));
            push(&app, &mut f, 3);
        }
        out.insert("v0.5.0".into(), f);
    }

    // v0.5.4 · streaming reasoning and live tool timer
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        let reasoning = "I should inspect choose_fold_cut and the boundary assertion first. The warm-prefix hold kept folding cheap; now I need the smallest guard that never splits an assistant tool call from its result.";
        app.running = true;
        app.streaming = Some(Streaming { text: String::new(), reasoning: String::new(), started_at: 0 });
        for i in 1..=8 {
            if let Some(s) = app.streaming.as_mut() { s.reasoning = reasoning.chars().take(reasoning.chars().count() * i / 8).collect(); }
            app.tick_count += 1; push(&app, &mut f, 2);
        }
        app.streaming = None;
        app.transcript.push(Block::Tool { id: "b1".into(), name: "bash".into(), args_summary: "$ cargo test --test context".into(), output: String::new(), status: "running".into(), duration_ms: None, started_at: app.now_ms().saturating_sub(1_200), expanded: false });
        for _ in 0..5 { app.tick_count += 1; push(&app, &mut f, 2); }
        out.insert("v0.5.4".into(), f);
    }

    // v0.6.0 · model deck overlay with effort selection
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        app.overlay = Some(Overlay::Model {
            index: 0,
            entries: vec![("deepseek".into(), "deepseek-v4-pro".into()), ("deepseek".into(), "deepseek-flash".into()), ("gateway".into(), "deepseek-v4-pro".into())],
            effort: "high".into(), effort_index: 1, message: None,
        });
        for (idx, effort) in [(0usize, "max"), (0, "high"), (1, "high"), (2, "high")] {
            if let Some(Overlay::Model { index, effort: e, .. }) = app.overlay.as_mut() { *index = idx; *e = effort.into(); }
            push(&app, &mut f, 2);
        }
        out.insert("v0.6.0".into(), f);
    }

    // v0.6.2 · sessions manager with search and list
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        let mk_meta = |id: &str, title: &str, updated_at: &str, provider: &str, model: &str| SessionMeta {
            id: id.into(), title: title.into(), title_auto: false, created_at: updated_at.into(), updated_at: updated_at.into(),
            cwd: env.cwd.to_string_lossy().to_string(), provider: provider.into(), model: model.into(), base_url: "https://api.deepseek.com".into(),
            reasoning_effort: "high".into(), mode: "auto-edit".into(), tool_pack: "all".into(), parent_id: None, forked_from: None,
            archived: false, depth: 0, spine: None, extra: BTreeMap::new(),
        };
        let metas = vec![
            mk_meta("ses_fold01", "Harden fold boundary", "2027-01-01T01:44:00Z", "deepseek", "deepseek-v4-pro"),
            mk_meta("ses_ctx02", "Inspect Context Tide ledger", "2026-12-31T22:18:00Z", "deepseek", "deepseek-v4-pro"),
            mk_meta("ses_tui03", "CJK overlay edges", "2026-12-31T19:03:00Z", "gateway", "deepseek-v4-pro"),
            mk_meta("ses_ocr04", "OCR sample fixture", "2026-12-30T12:40:00Z", "deepseek", "deepseek-flash"),
        ];
        app.overlay = Some(Overlay::Sessions { index: 0, query: String::new(), mode: SessionMode::List, entries: metas.clone(), message: None });
        for idx in [0usize, 1, 2, 3] {
            if let Some(Overlay::Sessions { index, .. }) = app.overlay.as_mut() { *index = idx; }
            push(&app, &mut f, 2);
        }
        app.overlay = Some(Overlay::Sessions { index: 0, query: "tide".into(), mode: SessionMode::Search, entries: vec![metas[1].clone()], message: None });
        push(&app, &mut f, 5);
        out.insert("v0.6.2".into(), f);
    }

    // v0.6.4 · provider list and editor
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        app.overlay = Some(Overlay::ProviderList { index: 0, message: None });
        for idx in [0usize, 1] {
            if let Some(Overlay::ProviderList { index, .. }) = app.overlay.as_mut() { *index = idx; }
            push(&app, &mut f, 2);
        }
        app.overlay = Some(Overlay::ProviderEdit {
            edit: ProviderEdit { id: Some("deepseek".into()), kind: "deepseek".into(), base_url: "https://api.deepseek.com".into(), api_key: "demo-key-not-used".into(), models: vec!["deepseek-v4-pro".into(), "deepseek-flash".into()], field: 0, message: None },
            message: Some("models fetched · route ready".into()),
        });
        for field in [0usize, 1, 2, 1] {
            if let Some(Overlay::ProviderEdit { edit, .. }) = app.overlay.as_mut() { edit.field = field; }
            push(&app, &mut f, 2);
        }
        out.insert("v0.6.4".into(), f);
    }

    // v0.7.0 · Context Tide ledger overlay with DeepSeek cost telemetry
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false);
        let l = ledger(318_000, 1_000_000, true);
        let lines: Vec<String> = hardeep::commands::format_ledger_public(&l).lines().map(String::from).collect();
        app.ledger = Some(l);
        app.overlay = Some(Overlay::Text { title: "CONTEXT TIDE".into(), lines, scroll: 0 });
        for sc in [0usize, 0, 2, 4, 6] {
            if let Some(Overlay::Text { scroll, .. }) = app.overlay.as_mut() { *scroll = sc; }
            push(&app, &mut f, 2);
        }
        out.insert("v0.7.0".into(), f);
    }

    // v0.7.1 · help overlay with key map and slash commands
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        app.overlay = Some(Overlay::Help { scroll: 0 });
        push(&app, &mut f, 4);
        for sc in [2usize, 5, 8, 5] {
            if let Some(Overlay::Help { scroll }) = app.overlay.as_mut() { *scroll = sc; }
            push(&app, &mut f, 2);
        }
        out.insert("v0.7.1".into(), f);
    }

    // v0.7.2 · launch update prompt
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        seed_transcript(&mut app, false); deposit_basic(&mut app, 318_000);
        push(&app, &mut f, 3);
        app.update_prompt = Some(UpdateInfo {
            current: "0.7.2".into(), latest: Some("0.7.3".into()), update_available: true,
            release_url: "https://github.com/Chuanhui-Zheng/HarDeep/releases/tag/v0.7.3".into(), error: None, checked_online: true,
        });
        push(&app, &mut f, 7);
        out.insert("v0.7.2".into(), f);
    }

    // v0.7.3 · current TUI walkthrough: launch, transcript, tree, tide, approval, caret
    {
        let mut f = Vec::new();
        let mut app = make_app(env, true, true, None, "abyss").await;
        app.title = "Harden fold boundary".into(); app.title_auto = false;
        app.transcript.push(Block::User { text: "Run the parser tests and explain the failure.".into(), clock: Some("19:38".into()), images: 0 });
        app.transcript.push(Block::Tool { id: "r1".into(), name: "read_file".into(), args_summary: "src/context.rs:430-455".into(), output: "441│ pub fn choose_fold_cut(...)".into(), status: "done".into(), duration_ms: Some(3), started_at: 0, expanded: false });
        app.transcript.push(Block::Assistant { text: "The boundary guard now rejects any cut that would leave a tool result at the head of the retained tail.\n\n- `choose_fold_cut` skips candidates whose role is `tool`\n- Added a regression test for split tool pairs\n- `cargo test --test context` passes: 46 tests, 0 failures".into(), reasoning: "The guard passes the focused suite. The cache-aware hold is still intact.".into(), latency_ms: Some(3120), ttft_ms: Some(620), usage: Some(AssistantUsage { input_tokens: 12_600, output_tokens: 288, reasoning_tokens: 0, cache_hit_rate: 0.98 }), resumed: false });
        let l = ledger(431_900, 1_000_000, true);
        app.ledger = Some(l.clone());
        push(&app, &mut f, 4);
        app.open_tree_overlay();
        push(&app, &mut f, 4);
        app.overlay = Some(Overlay::Text { title: "CONTEXT TIDE".into(), lines: hardeep::commands::format_ledger_public(&l).lines().map(String::from).collect(), scroll: 2 });
        push(&app, &mut f, 4);
        app.overlay = None;
        app.approvals.push_back(ApprovalPrompt { id: 2, tool: "bash".into(), risk: "execute".into(), reason: "runs tests in the workspace".into(), target: "cargo test --test context".into(), args: json!({}), index: 0 });
        push(&app, &mut f, 3);
        if let Some(p) = app.approvals.front_mut() { p.index = 1; }
        push(&app, &mut f, 3);
        app.approvals.clear();
        app.insert_input("Add a CJK-safe overlay edge test 与中文对齐");
        let base = 1_785_000_000_000u64;
        app.now_ms_override = Some(base + INPUT_BLINK_MS);
        push(&app, &mut f, 2);
        app.now_ms_override = Some(base + 2 * INPUT_BLINK_MS);
        push(&app, &mut f, 2);
        out.insert("v0.7.3".into(), f);
    }

    // v0.7.5 · compact Tianshu-style transcript: grouped tools, thinking tail, inline thinking toggle
    {
        let mut app = make_app(env, true, true, None, "abyss").await;
        let mut f = Vec::new();
        app.title = "Harden fold boundary".into(); app.title_auto = false;
        let base = 1_785_000_000_000u64;
        app.transcript.push(Block::User { text: "Inspect the fold boundary, run the parser tests and summarize the fix.".into(), clock: Some("19:42".into()), images: 0 });
        push(&app, &mut f, 3);
        let reasoning = "I should inspect choose_fold_cut in src/context.rs before touching the parser tests.\n\nThe failing assertion says the retained tail starts on a tool result, which means the assistant tool call was cut away from its answer.\n\nLet me scan the balanced candidate positions and keep every assistant tool call paired with its result.\n\nThe boundary scan starts one message back, so I want to verify that the first retained message is never a lone tool result.\n\nI also need to check the warm-prefix hold so the fold only triggers after the cached prefix has been exceeded.\n\nNext I will run the focused context suite, read the diff stat and inspect the patch card before reporting back.\n\nThe edit is small and checkpointed, so I can verify it with the focused test command and keep the existing cache behaviour intact.\n\nFinally I will summarize the change, the verification command and the reason the shared prefix stayed cached.\n\nBefore editing, I will check that the fold cut logic never splits a tool result from its matching call.\n\nThe focused test command is fast and offline, so I can rerun it after the patch and compare the diff stat.\n\nThis reasoning stays available inline even after the transcript collapses to a single summary line.\n\nI will keep the tool calls grouped so the transcript stays compact and the important evidence remains close to the answer.\n\nIf the boundary test fails again, I will read the exact assertion and adjust the candidate scan instead of widening the fold budget.\n\nThe shared prefix hash must stay stable, so I will avoid changing prompts or tool schemas during this fix.\n\nAfter the patch passes I will report the command, the failing boundary and the verified result in plain language.\n\nI should also check that no other parser tests depend on the old cut position before finishing this turn.".to_string();
        app.running = true;
        app.now_ms_override = Some(base + 1200);
        app.streaming = Some(Streaming { text: String::new(), reasoning: reasoning.chars().take(260).collect(), started_at: base });
        for step in 1usize..=6 {
            app.tick_count += 4;
            app.now_ms_override = Some(base + 600 + step as u64 * 420);
            if let Some(st) = app.streaming.as_mut() { st.reasoning = reasoning.chars().take(260 + step * 95).collect(); }
            push(&app, &mut f, 1);
        }
        app.streaming = None; app.running = false; app.now_ms_override = Some(base);
        // Grouped explore cards
        app.transcript.push(Block::Tool { id: "r1".into(), name: "read_file".into(), args_summary: "src/context.rs:430-470".into(), output: (430..=447).map(|i| format!("{i}│ {}", if i == 441 { "pub fn choose_fold_cut(messages: &[Message], start: usize, tail_budget: usize) -> Option<usize> {" } else if i == 442 { "    if messages.get(start).map(|m| m.role.as_str()) == Some(\"tool\") { return None; }" } else { "    // balanced boundary scan" })).collect::<Vec<_>>().join("\n"), status: "done".into(), duration_ms: Some(3), started_at: 0, expanded: false });
        app.transcript.push(Block::Tool { id: "g1".into(), name: "grep".into(), args_summary: "/choose_fold_cut/ · src".into(), output: "src/context.rs:441:pub fn choose_fold_cut(...)\nsrc/context.rs:512:    choose_fold_cut(&messages, ...)\ntests/context.rs:88:    choose_fold_cut(&messages, ...)".into(), status: "done".into(), duration_ms: Some(5), started_at: 0, expanded: false });
        app.transcript.push(Block::Tool { id: "r2".into(), name: "read_file".into(), args_summary: "tests/context.rs:80-110".into(), output: "80│ #[test]\n88│     choose_fold_cut(&messages, ...)".into(), status: "done".into(), duration_ms: Some(2), started_at: 0, expanded: false });
        // Grouped safe bash commands
        app.transcript.push(Block::Tool { id: "b1".into(), name: "bash".into(), args_summary: "$ cargo test --test context".into(), output: "running 46 tests\ntest fold_cut_respects_tool_pairs ... ok\ntest append_only_chronicles ... ok\n\ntest result: ok. 46 passed; 0 failed\n[exit 0 · 1.4s · sandbox seatbelt · network off]".into(), status: "done".into(), duration_ms: Some(1400), started_at: 0, expanded: false });
        app.transcript.push(Block::Tool { id: "b2".into(), name: "bash".into(), args_summary: "$ git diff --stat".into(), output: " src/context.rs | 6 ++++--\n tests/context.rs | 14 ++++++++++++++\n 2 files changed, 17 insertions(+), 3 deletions(-)".into(), status: "done".into(), duration_ms: Some(40), started_at: 0, expanded: false });
        app.transcript.push(Block::Tool { id: "b3".into(), name: "bash".into(), args_summary: "$ git status --short".into(), output: " M src/context.rs\n M tests/context.rs".into(), status: "done".into(), duration_ms: Some(25), started_at: 0, expanded: false });
        // A patch card
        app.transcript.push(Block::Tool { id: "e1".into(), name: "edit_file".into(), args_summary: "src/context.rs".into(), output: "Replaced 1 occurrence in src/context.rs (checkpoint cp_07).".into(), status: "done".into(), duration_ms: Some(6), started_at: 0, expanded: false });
        let final_text = "The boundary guard now rejects any cut that would leave a tool result at the head of the retained tail:\n\n- `choose_fold_cut` skips candidates whose role is `tool`\n- Added a regression test for split tool pairs\n- `cargo test --test context` passes: 46 tests, 0 failures\n\nFolding only ran after the warm-prefix hold, so earlier chronicles stayed byte-identical and the shared prefix remains cached.";
        app.transcript.push(Block::Assistant { text: final_text.into(), reasoning: reasoning.clone(), latency_ms: Some(3120), ttft_ms: Some(620), usage: Some(AssistantUsage { input_tokens: 12_600, output_tokens: 288, reasoning_tokens: 0, cache_hit_rate: 0.98 }), resumed: false });
        app.ledger = Some(ledger(431_900, 1_000_000, true));
        push(&app, &mut f, 6);
        // Expand the bash group via its summary key; clickable lines map to the same state.
        app.expanded_tools.insert("group:bash:b1".into());
        push(&app, &mut f, 2);
        let top = app.measured_max_scroll.get();
        app.scroll = top;
        push(&app, &mut f, 4);
        app.scroll = 0;
        app.expanded_tools.remove("group:bash:b1");
        push(&app, &mut f, 3);
        // Expand thinking inline by clicking the summary line, then collapse it again.
        let think_key = format!("thinking:{}", app.transcript.len() - 1);
        let think_row = app.snapshot(108, 32).iter().position(|l| l.contains("Thought")).unwrap();
        app.handle_mouse_click(6, think_row).await;
        app.jump_to_block(app.transcript.len() - 1);
        push(&app, &mut f, 4);
        app.scroll = 0;
        push(&app, &mut f, 3);
        app.expanded_tools.remove(&think_key);
        push(&app, &mut f, 3);
        app.insert_input("Add a regression test for the warm hold boundary too.");
        app.now_ms_override = Some(base + INPUT_BLINK_MS);
        push(&app, &mut f, 3);
        app.now_ms_override = Some(base + 2 * INPUT_BLINK_MS);
        push(&app, &mut f, 2);
        out.insert("v0.7.5".into(), f);
    }

    out
}

const INPUT_BLINK_MS: u64 = 1000;

#[tokio::main]
async fn main() {
    let home = tmp("hardeep-rel-home");
    let cwd = tmp("hardeep-rel-ws");
    let env = Env { home: home.clone(), cwd: cwd.clone() };
    let data = scenarios(&env).await;
    println!("{}", serde_json::to_string(&data).unwrap());
    let _ = fs::remove_dir_all(&home); let _ = fs::remove_dir_all(&cwd);
}
