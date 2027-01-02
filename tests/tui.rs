use hardeep::commands::TuiLaunchOptions;
use hardeep::context::{FoldInfo, Ledger, LedgerCounts, LedgerThresholds};
use hardeep::core::*;
use hardeep::host::*;
use hardeep::tools::{ApprovalDecision, ApprovalRequest};
use hardeep::tui::*;
use hardeep::update::UpdateInfo;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn base_config() -> Value {
    json!({
        "provider": "test", "model": "test-model", "reasoningEffort": "high", "mode": "auto-edit", "theme": "abyss", "toolPack": "core",
        "models": {"test-model": {"label": "Test model", "contextWindow": 1000000, "maxOutput": 65536, "reasoning": true, "supportsEffort": false, "defaultEffort": "high", "efforts": ["high"]}},
        "providers": {"test": {"kind": "openai-compatible", "label": "Test endpoint", "baseUrl": "https://example.invalid/v1", "enabled": true, "models": ["test-model", "test-model-2"], "modelMeta": {}}}
    })
}
async fn setup_host(home: &TempDir, cwd: &TempDir, config: Option<Value>, workspace: &[(&str, &str)], trusted: bool) -> Arc<Host> {
    if let Some(cfg) = config { fs::write(home.path().join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap(); }
    fs::write(home.path().join("auth.json"), json!({"providers":{"test":{"apiKey":"sk-test"}}}).to_string()).unwrap();
    for (rel, content) in workspace { let p = cwd.path().join(rel); if let Some(parent) = p.parent() { fs::create_dir_all(parent).unwrap(); } fs::write(p, content).unwrap(); }
    Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(trusted), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap()
}
fn init(skip_launch: bool) -> TuiInit { TuiInit { skip_launch, cols: 108, rows: 32, color_mode: Some("none".into()), clock_text: Some("10:30".into()), now_ms: Some(1_700_000_000_000), ..Default::default() } }
async fn setup_app(config: Option<Value>, workspace: &[(&str, &str)], skip_launch: bool) -> (TempDir, TempDir, Arc<Host>, TuiApp) {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let host = setup_host(&home, &cwd, config, workspace, true).await;
    let app = TuiApp::create(host.clone(), TuiLaunchOptions::default(), init(skip_launch)).await.unwrap();
    (home, cwd, host, app)
}

#[tokio::test]
async fn launch_screen_logo_inputs_route_and_enter_to_main() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], false).await;
    assert_eq!(app.screen, ScreenKind::Launch);
    let lines = app.snapshot(108, 32);
    assert_eq!(lines.len(), 32);
    for l in &lines { assert!(string_width(l) <= 108, "line too wide: {l}"); }
    let plain = lines.join("\n");
    assert!(plain.contains("█     █  █████  ██████"), "{plain}");
    let logo_rows = lines.iter().filter(|l| l.contains('█') && string_width(l) > 60).count(); assert!(logo_rows >= 9);
    assert!(plain.contains("DeepSeek-native terminal harness")); assert!(plain.contains("v0.7.6")); assert!(plain.contains("Ask anything"));
    assert!(plain.contains("Build")); assert!(plain.contains("test/test-model")); assert!(plain.contains("high")); assert!(plain.contains("auto-edit"));
    assert!(plain.contains("Enter") && plain.contains("Shift+Tab") && plain.contains("commands") && plain.contains("⌂"));
    assert!(!plain.contains("SESSION"));
    assert!(!plain.contains('⇧'));
    app.insert_input("draft"); assert!(app.snapshot(108, 32).join("\n").contains("draft")); app.clear_input();
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Main); assert!(app.runtime.is_some()); assert_eq!(host.runtimes.lock().unwrap().len(), 1);
    let main = app.snapshot(108, 32).join("\n");
    assert!(main.contains("◉ HAR⋆DEEP")); assert!(main.contains("+ New session")); assert!(main.contains("Shift+Tab auto-edit")); assert!(main.contains("ctx [") && main.contains("0.0%"));
    host.shutdown().await;
}

#[tokio::test]
async fn launch_screen_slash_commands_run_without_entering_session() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], false).await;
    assert_eq!(app.screen, ScreenKind::Launch);
    assert!(app.runtime_id.is_none());
    app.handle_key(TuiKey::ch("/")).await.unwrap();
    let popup = app.popup.as_ref().expect("slash popup should open on the launch screen");
    assert!(popup.matches.iter().any(|m| m.name == "provider"));
    for c in ["p", "r", "o", "v"] { app.handle_key(TuiKey::ch(c)).await.unwrap(); }
    assert_eq!(app.popup.as_ref().unwrap().matches[0].name, "provider");
    app.handle_key(TuiKey::tab()).await.unwrap();
    assert_eq!(app.input, "/provider ");
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::ProviderList { .. })));
    assert_eq!(app.screen, ScreenKind::Launch);
    assert!(app.runtime_id.is_none(), "/provider on home must not create a session");
    assert!(app.transcript.is_empty());
    let snap = app.snapshot(108, 32).join("\n");
    assert!(snap.contains("PROVIDER"), "provider overlay must render over the launch screen:\n{snap}");
    app.handle_key(TuiKey::escape()).await.unwrap();
    app.insert_input("/theme dawn");
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.theme_name, "dawn");
    assert_eq!(app.screen, ScreenKind::Launch);
    assert!(app.runtime_id.is_none());
    app.insert_input("/help");
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::Help { .. })));
    assert_eq!(app.screen, ScreenKind::Launch);
    host.shutdown().await;
}

#[tokio::test]
async fn main_welcome_layout_status_bar_narrow_and_short_sizes() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[("README.md", "hi\n")], true).await;
    assert_eq!(app.screen, ScreenKind::Main);
    let lines = app.snapshot(108, 32);
    assert_eq!(lines.len(), 32);
    for l in &lines { assert!(string_width(l) <= 108); }
    assert!(lines[0].contains("◉ HAR⋆DEEP") && lines[0].contains("New session") && lines[0].contains("+ New session"));
    assert!(lines[1].chars().all(|c| c == '─'));
    let plain = lines.join("\n");
    assert!(plain.contains("█     █  █████  ██████")); assert!(plain.contains("v0.7.6"));
    assert!(plain.contains("test/test-model") && plain.contains("high") && plain.contains("◆ auto-edit"));
    assert!(plain.contains("Ask anything"));
    let status = &lines[31];
    assert!(status.contains("Shift+Tab auto-edit") && status.contains("test/test-model") && status.contains("high") && status.contains("ctx [") && status.contains("0.0%"));
    let wide = app.snapshot(120, 32);
    assert!(wide[31].contains("? help") && wide[31].contains("● model: test/test-model"), "{}", wide[31]);
    for removed in ["SESSION ", "CONTEXT HORIZON", "CHANGES", "GOAL", "capsules", "dupes", "summaries", "fold 68%"] { assert!(!plain.contains(removed), "main view should not include {removed}"); }
    // welcome moved lower than center-top: giant logo begins at least row 6 (0-based)
    let logo_start = lines.iter().position(|l| l.contains("█     █  █████")).unwrap();
    assert!(logo_start >= 6, "welcome logo should be shifted lower, started at row {logo_start}");
    app.ledger = Some(Ledger { used_tokens: 11_000, window: 1_000_000, ratio: 0.011, thresholds: LedgerThresholds { compact_at: 0.68, critical_at: 0.86, target: 0.32, defer_growth: 0.08, cache_aware: true }, ..Default::default() });
    assert!(app.snapshot(108, 32)[31].contains("ctx [") && app.snapshot(108, 32)[31].contains("1.1%"));
    let narrow = app.snapshot(80, 24); assert_eq!(narrow.len(), 24); for l in &narrow { assert!(string_width(l) <= 80, "narrow line too wide: {l}"); }
    assert!(narrow.join("\n").contains("Ask anything")); assert!(narrow.last().unwrap().contains("ctx [") && narrow.last().unwrap().contains("1.1%"));
    let short = app.snapshot(72, 14); assert_eq!(short.len(), 14); assert!(short[0].contains("+ New session"));
    for l in &short { assert!(string_width(l) <= 72); }
    host.shutdown().await;
}

#[tokio::test]
async fn input_uses_real_terminal_cursor_for_ime_on_launch_and_main() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], false).await;
    app.now_ms_override = Some(0);
    assert_eq!(app.screen, ScreenKind::Launch);
    app.focus_composer();
    let s0 = app.render_screen(108, 32);
    let (cx0, cy0) = s0.cursor.expect("launch input should expose a real cursor position for IME");
    app.insert_input("nihao");
    let s1 = app.render_screen(108, 32);
    let (cx1, cy1) = s1.cursor.expect("launch cursor after typing");
    assert_eq!(cy1, cy0);
    assert!(cx1 > cx0, "caret should advance with input: {cx0} -> {cx1}");
    app.clear_input();
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Main);
    let s2 = app.render_screen(108, 32);
    let (cx2, cy2) = s2.cursor.expect("main composer should expose a real cursor position for IME");
    assert!(cx2 > 0 && cy2 > 0);
    app.open_provider_overlay();
    assert!(app.render_screen(108, 32).cursor.is_none(), "cursor should hide while an overlay is open");
    host.shutdown().await;
}

#[tokio::test]
async fn input_caret_blinks_on_launch_and_main() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], false).await;
    app.now_ms_override = Some(0);
    app.focus_composer();
    app.tick().await;
    assert!(app.input_blink_visible());
    let launch_on = app.render_screen(108, 32);
    assert!(launch_on.cursor.is_some(), "launch caret should be visible in the on phase");
    app.now_ms_override = Some(INPUT_BLINK_MS);
    app.force_redraw = false;
    app.tick().await;
    assert!(!app.input_blink_visible());
    assert!(app.force_redraw, "blink phase change must request a redraw while idle");
    assert!(app.render_screen(108, 32).cursor.is_none(), "launch caret should hide in the off phase");
    app.now_ms_override = Some(0);
    app.tick().await;
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Main);
    app.now_ms_override = Some(0);
    let main_on = app.render_screen(108, 32);
    let main_caret = main_on.cursor.expect("main caret should be visible in the on phase");
    assert!(main_caret.0 > 0 && main_caret.1 > 0);
    app.now_ms_override = Some(INPUT_BLINK_MS);
    app.tick().await;
    assert!(app.render_screen(108, 32).cursor.is_none(), "main caret should hide in the off phase");
    host.shutdown().await;
}

#[test]
fn fill_rect_clears_wide_glyph_halves_at_overlay_edges() {
    let theme = builtin_themes().get("abyss").unwrap().clone();
    let mut screen = Screen::new(24, 4, &theme);
    screen.write(0, 2, "中文中文中文中文", Style::new(), 24);
    screen.fill_rect(5, 1, 10, 3, Style::new());
    screen.draw_box(5, 1, 10, 3, Style::new(), Style::new(), None, Style::new());
    let lines = screen.to_lines();
    for (y, line) in lines.iter().enumerate() {
        assert!(string_width(line) <= 24, "row {y} width overflow: {line:?}");
    }
    let row = &lines[2];
    let prefix: String = row.chars().take_while(|c| *c != '│').collect();
    assert_eq!(string_width(&prefix), 5, "left border must stay at column 5: {row:?}");
}

#[tokio::test]
async fn main_caret_advances_through_trailing_spaces() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.now_ms_override = Some(0);
    app.focus_composer();
    let before = app.render_screen(108, 32).cursor.expect("caret visible");
    app.insert_input(" ");
    let one = app.render_screen(108, 32).cursor.expect("caret visible after first space");
    assert_eq!(one.1, before.1);
    assert_eq!(one.0, before.0 + 1, "space must move the blinking caret");
    app.insert_input("  ");
    let three = app.render_screen(108, 32).cursor.expect("caret visible after spaces");
    assert_eq!(three.0, before.0 + 3);
    host.shutdown().await;
}

#[test]
fn ansi256_palette_does_not_collapse_to_white() {
    // Terminal.app uses TERM=xterm-256color without COLORTERM=truecolor.
    let bg = sgr_style(&Style::new().fg("#e6f2fb").bg("#05080d"), "256");
    assert!(!bg.ends_with(";48;5;255"), "dark background must not map to ANSI 255 white: {bg}");
    assert!(bg.contains("48;5;232"), "default dark background should map to ANSI 232: {bg}");
    let teal = sgr_style(&Style::new().fg("#3ce6c4"), "256");
    assert_ne!(teal, "38;5;255", "teal accent must not map to white");
    let red = sgr_style(&Style::new().fg("#ff6b7a"), "256");
    assert!(!red.ends_with(";255"), "red accent must not map to white: {red}");
}

#[tokio::test]
async fn palettes_are_black_teal_blue_and_ansi_modes_work() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    for name in ["abyss", "dawn", "kelp", "mono"] { assert!(app.themes.contains_key(name)); }
    let abyss = &app.themes["abyss"];
    assert_eq!(abyss.bg, "#05080d"); assert_eq!(abyss.accent, "#3ce6c4"); assert_eq!(abyss.accent2, "#5aa9ff");
    assert_eq!(abyss.user_bg, "#0d2238"); assert_eq!(abyss.user_label, "#7bc4ff");
    let rgb = parse_hex(&abyss.bg); assert!(rgb.0 < 10 && rgb.1 < 15 && rgb.2 < 20);
    for name in ["abyss", "dawn", "kelp", "mono"] {
        app.theme_name = name.into();
        let lines = app.snapshot(108, 32); assert_eq!(lines.len(), 32); assert!(lines.join("\n").contains("HAR⋆DEEP"));
        let ansi = app.snapshot_ansi(100, 28, "truecolor"); assert!(ansi.contains("\x1b[0;") && ansi.contains("38;2;"));
        let plain = app.snapshot_ansi(100, 28, "none"); assert!(!plain.contains('\x1b'));
        let ansi256 = app.snapshot_ansi(80, 24, "256"); assert!(ansi256.contains("38;5;"));
        let ansi16 = app.snapshot_ansi(80, 24, "16"); assert!(ansi16.contains("\x1b[0;"));
    }
    host.shutdown().await;
}

#[tokio::test]
async fn ansi_frame_uses_crlf_and_paints_every_row_to_full_width() {
    let (_home, _cwd, host, app) = setup_app(Some(base_config()), &[], true).await;
    for mode in ["truecolor", "256", "16", "none"] {
        let ansi = app.snapshot_ansi(80, 24, mode);
        let rows: Vec<&str> = ansi.split("\r\n").collect();
        assert_eq!(rows.len(), 24, "{mode}: rows must be separated by explicit CRLF");
        assert_eq!(ansi.matches('\n').count(), 23);
        for row in &rows {
            assert!(!row.contains('\n'), "{mode}: bare LF breaks raw-mode cursor tracking");
            let mut plain = String::new();
            let mut chars = row.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '\x1b' {
                    assert_eq!(chars.next(), Some('['), "unexpected ESC sequence");
                    for n in chars.by_ref() { if n.is_ascii_alphabetic() { break; } }
                } else { plain.push(c); }
            }
            assert_eq!(string_width(&plain), 80, "{mode}: every row must clear/paint full width");
        }
    }
    host.shutdown().await;
}

#[tokio::test]
async fn onboarding_starts_vendor_free_and_flows_trust_setup_ready_launch_main() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    // trust screen starts when workspace is untrusted
    let host = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(false), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let mut app = TuiApp::create(host.clone(), TuiLaunchOptions::default(), TuiInit { initial_screen: Some(ScreenKind::Trust), skip_launch: true, ..init(false) }).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Trust);
    assert!(app.snapshot(108, 32).join("\n").contains("trust gate"));
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Setup);
    assert_eq!(app.onboarding.provider_kind, "auto"); assert_eq!(app.onboarding.base_url, "");
    assert_eq!(host.config().providers.len(), 0);
    let setup = app.snapshot(108, 32).join("\n");
    assert!(setup.contains("Auto-detect") && setup.contains("Probe the URL")); assert!(!setup.contains("deepseek"));
    let mut seen = vec![app.onboarding.provider_kind.clone()];
    for _ in 0..PROVIDER_KINDS.len() - 1 { app.setup_cycle_provider(1); seen.push(app.onboarding.provider_kind.clone()); }
    assert_eq!(seen, vec!["auto", "openai-compatible", "anthropic-compatible", "deepseek", "gemini"]);
    app.setup_cycle_provider(1); assert_eq!(app.onboarding.provider_kind, "auto");
    app.onboarding.connect_index = 1; app.onboarding.base_url = "not-a-url".into(); app.handle_key(TuiKey::enter()).await.unwrap();
    assert!(app.onboarding.error.as_deref().unwrap_or("").contains("valid http(s) base URL"));
    app.onboarding.base_url = "https://api.example.com/v1".into(); app.onboarding.connect_index = 2; app.handle_key(TuiKey::enter()).await.unwrap();
    assert!(app.onboarding.error.as_deref().unwrap_or("").contains("Enter the API key")); assert_eq!(app.screen, ScreenKind::Setup);
    app.onboarding.base_url = "http://127.0.0.1:11434/v1".into();
    app.onboarding.resolved_kind = Some("openai-compatible".into()); app.onboarding.provider_id = Some("local".into());
    app.onboarding.models = vec!["deepseek-local".into(), "local-b".into()];
    app.onboarding.selected = ["deepseek-local".to_string()].into_iter().collect();
    app.onboarding.setup_step = "models".into();
    app.submit_setup_models().await.unwrap();
    assert_eq!(app.screen, ScreenKind::Ready);
    assert_eq!(host.config().providers.keys().collect::<Vec<_>>(), vec!["local"]);
    assert_eq!(host.config().providers["local"].kind, "openai-compatible");
    assert_eq!(host.selection().unwrap().provider, "local");
    host.shutdown().await;
    let host2 = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let mut app2 = TuiApp::create(host2.clone(), TuiLaunchOptions::default(), init(false)).await.unwrap();
    // ready -> launch -> main using same saved config
    app2.screen = ScreenKind::Ready;
    app2.selection = host2.selection();
    app2.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app2.screen, ScreenKind::Launch);
    assert!(app2.snapshot(108, 32).join("\n").contains("local/deepseek-local"));
    app2.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app2.screen, ScreenKind::Main);
    assert_eq!(app2.runtime.as_ref().unwrap().lock().await.selection.as_ref().unwrap().provider, "local");
    app2.open_model_overlay(); assert!(matches!(app2.overlay, Some(Overlay::Model { .. }))); assert!(app2.snapshot(108, 32).join("\n").contains("MODEL DECK"));
    host2.shutdown().await;
}

#[tokio::test]
async fn setup_model_selection_supports_move_space_select_all_none_and_invert() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let host = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let mut app = TuiApp::create(host.clone(), TuiLaunchOptions::default(), init(false)).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Setup);
    app.onboarding.setup_step = "models".into();
    app.onboarding.models = vec!["a".into(), "b".into(), "c".into(), "d".into()];
    app.onboarding.selected = ["a".to_string(), "b".to_string()].into_iter().collect();
    app.onboarding.model_index = 0;
    // arrows and j/k move the cursor
    app.handle_key(TuiKey::down()).await.unwrap(); assert_eq!(app.onboarding.model_index, 1);
    app.handle_key(TuiKey::up()).await.unwrap(); assert_eq!(app.onboarding.model_index, 0);
    app.handle_key(TuiKey::ch("j")).await.unwrap(); assert_eq!(app.onboarding.model_index, 1);
    app.handle_key(TuiKey::ch("k")).await.unwrap(); assert_eq!(app.onboarding.model_index, 0);
    app.handle_key(TuiKey::ch("j")).await.unwrap();
    // space toggles the current row
    app.handle_key(TuiKey::ch(" ")).await.unwrap();
    assert!(!app.onboarding.selected.contains("b"));
    app.handle_key(TuiKey::ch(" ")).await.unwrap();
    assert!(app.onboarding.selected.contains("b"));
    // a selects all, n clears all, i inverts
    app.handle_key(TuiKey::ch("a")).await.unwrap();
    assert_eq!(app.onboarding.selected.len(), 4);
    let snap = app.snapshot(108, 32).join("\n");
    assert!(snap.contains("4 models found · 4 selected") && snap.contains("a select all") && snap.contains("n none"), "{snap}");
    app.handle_key(TuiKey::ch("n")).await.unwrap();
    assert!(app.onboarding.selected.is_empty());
    app.handle_key(TuiKey::ch("i")).await.unwrap();
    assert_eq!(app.onboarding.selected.len(), 4);
    app.handle_key(TuiKey::ch("n")).await.unwrap();
    app.handle_key(TuiKey::home()).await.unwrap(); assert_eq!(app.onboarding.model_index, 0);
    app.handle_key(TuiKey::end()).await.unwrap(); assert_eq!(app.onboarding.model_index, 3);
    host.shutdown().await;
}

#[tokio::test]
async fn overlay_navigation_select_and_escape_write_back_to_state() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    // MODEL DECK: up/down/j/k/e/enter/esc must actually update the overlay/state
    app.open_model_overlay();
    assert!(matches!(app.overlay, Some(Overlay::Model { .. })));
    app.handle_key(TuiKey::down()).await.unwrap();
    match &app.overlay { Some(Overlay::Model { index, .. }) => assert_eq!(*index, 1, "down must move model selection"), other => panic!("{other:?}") }
    app.handle_key(TuiKey::up()).await.unwrap();
    match &app.overlay { Some(Overlay::Model { index, .. }) => assert_eq!(*index, 0), other => panic!("{other:?}") }
    app.handle_key(TuiKey::ch("j")).await.unwrap();
    match &app.overlay { Some(Overlay::Model { index, .. }) => assert_eq!(*index, 1), other => panic!("{other:?}") }
    app.handle_key(TuiKey::ch("k")).await.unwrap();
    match &app.overlay { Some(Overlay::Model { index, .. }) => assert_eq!(*index, 0), other => panic!("{other:?}") }
    app.overlay = Some(Overlay::Model { index: 0, entries: vec![("test".into(), "deepseek-flash".into()), ("test".into(), "deepseek-v4-pro".into())], effort: "low".into(), effort_index: 0, message: None });
    app.handle_key(TuiKey::ch("e")).await.unwrap();
    match &app.overlay { Some(Overlay::Model { effort, .. }) => assert_eq!(effort, "high", "e must cycle effort in the overlay"), _ => unreachable!() }
    app.handle_key(TuiKey::escape()).await.unwrap();
    assert!(app.overlay.is_none());
    app.open_model_overlay();
    app.handle_key(TuiKey::down()).await.unwrap();
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert!(app.overlay.is_none());
    assert_eq!(app.selection.as_ref().unwrap().model, "test-model-2");
    // PROVIDER panel: enter edit, up/down field, Esc closes the whole provider overlay
    app.open_provider_overlay();
    assert!(matches!(app.overlay, Some(Overlay::ProviderList { .. })));
    app.handle_key(TuiKey::up()).await.unwrap();
    app.handle_key(TuiKey::down()).await.unwrap();
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::ProviderEdit { .. })));
    app.handle_key(TuiKey::down()).await.unwrap();
    match &app.overlay { Some(Overlay::ProviderEdit { edit, .. }) => assert_eq!(edit.field, 1), other => panic!("{other:?}") }
    app.handle_key(TuiKey::up()).await.unwrap();
    match &app.overlay { Some(Overlay::ProviderEdit { edit, .. }) => assert_eq!(edit.field, 0), other => panic!("{other:?}") }
    app.handle_key(TuiKey::escape()).await.unwrap();
    assert!(app.overlay.is_none(), "Esc in provider edit must close the panel");
    app.open_provider_overlay();
    app.handle_key(TuiKey::escape()).await.unwrap();
    assert!(app.overlay.is_none(), "Esc in provider list must close the panel");
    // HELP and TEXT overlays: scrolling must write back to state (use a short terminal so content overflows)
    app.cols = 108; app.rows = 16;
    app.overlay = Some(Overlay::Help { scroll: 0 });
    app.handle_key(TuiKey::down()).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::Help { scroll: 1 })));
    app.handle_key(TuiKey::ch("k")).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::Help { scroll: 0 })));
    app.handle_key(TuiKey::page_down()).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::Help { scroll: 8 })));
    app.handle_key(TuiKey::escape()).await.unwrap();
    assert!(app.overlay.is_none());
    app.overlay = Some(Overlay::Text { title: "TEST".into(), lines: (0..20).map(|i| format!("line {i}")).collect(), scroll: 0 });
    app.handle_key(TuiKey::down()).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::Text { scroll: 1, .. })));
    app.handle_key(TuiKey::ch("j")).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::Text { scroll: 2, .. })));
    app.handle_key(TuiKey::end()).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::Text { scroll: 12, .. })), "{:?}", app.overlay);
    app.handle_key(TuiKey::escape()).await.unwrap();
    assert!(app.overlay.is_none());
    app.cols = 108; app.rows = 32;
    // long popup text must wrap to the next line instead of ending with "..."
    let long = format!("{}TAIL_MARKER", "deepseek ".repeat(30));
    app.overlay = Some(Overlay::Text { title: "WRAP".into(), lines: vec![long], scroll: 0 });
    let wrapped_snap = app.snapshot(108, 32).join("\n");
    assert!(wrapped_snap.contains("TAIL_MARKER"), "wrapped tail missing:\n{wrapped_snap}");
    assert!(!wrapped_snap.contains("deepseek…"), "popup text should wrap, not truncate:\n{wrapped_snap}");
    // SESSIONS list: up/down must move the overlay cursor; Esc closes
    app.open_sessions_overlay();
    let n = match &app.overlay { Some(Overlay::Sessions { entries, index, .. }) => { assert!(*index < entries.len()); entries.len() }, other => panic!("{other:?}") };
    if n > 1 {
        let start = match &app.overlay { Some(Overlay::Sessions { index, .. }) => *index, _ => 0 };
        app.handle_key(TuiKey::up()).await.unwrap();
        assert!(matches!(app.overlay, Some(Overlay::Sessions { index, .. }) if index == start.saturating_sub(1)));
        app.handle_key(TuiKey::down()).await.unwrap();
        assert!(matches!(app.overlay, Some(Overlay::Sessions { index, .. }) if index == start.min(n - 1)));
    }
    app.handle_key(TuiKey::escape()).await.unwrap();
    assert!(app.overlay.is_none());
    host.shutdown().await;
}

#[tokio::test]
async fn token_speed_excludes_ttft_and_counts_reasoning_tokens() {
    let usage = AssistantUsage { input_tokens: 1000, output_tokens: 100, reasoning_tokens: 20, cache_hit_rate: 0.0 };
    let tps = token_speed(&usage, Some(2000), Some(500)).expect("tps");
    assert!((tps - 80.0).abs() < 1e-9, "expected (100 output + 20 reasoning) / (2.0s - 0.5s TTFT) = 80 tk/s, got {tps}");
    assert!((token_speed(&usage, Some(2000), None).unwrap() - 60.0).abs() < 1e-9, "without TTFT fall back to full latency");
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.transcript = vec![Block::Assistant { text: "answer".into(), reasoning: "thought".into(), latency_ms: Some(2000), ttft_ms: Some(500), usage: Some(usage), resumed: false }];
    let snap = app.snapshot(108, 32).join("\n");
    assert!(snap.contains("80.0 tk/s"), "header should use decode-only tk/s:\n{snap}");
    assert!(!snap.contains("60.0 tk/s"), "TTFT must not be in the denominator:\n{snap}");
    host.shutdown().await;
}

#[tokio::test]
async fn markdown_tables_render_with_box_drawing() {
    let (_home, _cwd, host, app) = setup_app(Some(base_config()), &[], true).await;
    let mut app = app;
    app.transcript = vec![Block::Assistant { text: "评分\n\n| 维度 | 分 | 依据 |\n|---|---|---|\n| 上下文 | 8.5/10 | append-only fold |\n| 工具 | 8/10 | sandbox |".into(), reasoning: String::new(), latency_ms: Some(1000), ttft_ms: Some(500), usage: None, resumed: false }];
    let joined = app.snapshot(108, 32).join("\n");
    assert!(joined.contains('┌') && joined.contains('┬') && joined.contains('└') && joined.contains('┴'), "{joined}");
    assert!(joined.contains("维度") && joined.contains("8.5/10") && joined.contains("append-only fold"), "{joined}");
    assert!(!joined.contains("|---|"), "raw table separator leaked:\n{joined}");
    host.shutdown().await;
}

#[tokio::test]
async fn tools_group_compact_cards_and_click_expands_intermediate_stats_hidden() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.transcript = vec![
        Block::User { text: "run command".into(), clock: Some("10:00".into()), images: 0 },
        Block::Assistant { text: "calling tool".into(), reasoning: "need output".into(), latency_ms: Some(1000), ttft_ms: Some(500), usage: Some(AssistantUsage { input_tokens: 100, output_tokens: 10, reasoning_tokens: 0, cache_hit_rate: 0.0 }), resumed: false },
        Block::Tool { id: "t1".into(), name: "bash".into(), args_summary: "$ echo hi".into(), output: "line-one\nline-two\nline-three\nline-four\nline-five".into(), status: "done".into(), duration_ms: Some(120), started_at: 0, expanded: false },
        Block::Tool { id: "t2".into(), name: "bash".into(), args_summary: "$ pwd".into(), output: "/tmp".into(), status: "done".into(), duration_ms: Some(40), started_at: 0, expanded: false },
        Block::Assistant { text: "done".into(), reasoning: String::new(), latency_ms: Some(2000), ttft_ms: Some(800), usage: Some(AssistantUsage { input_tokens: 200, output_tokens: 20, reasoning_tokens: 0, cache_hit_rate: 0.0 }), resumed: false },
    ];
    let snap = app.snapshot(108, 32).join("\n");
    assert!(!snap.contains("line-one"), "collapsed group output should be hidden:\n{snap}");
    assert!(snap.contains("✓ Ran 2 shell commands"), "{snap}");
    let body = snap.split("Shift+Tab auto-edit").next().unwrap_or(&snap);
    assert!(!body.contains("Ctrl+O") && !snap.contains("Ctrl+T"), "Ctrl+O/Ctrl+T hints must be gone from the UI:\n{snap}");
    assert!(snap.contains("✶ HAR · Thought") && snap.contains("lines") && snap.contains("chars"), "thinking summary line missing:\n{snap}");
    assert!(!snap.contains("click to expand") && !snap.contains("click to collapse"), "thinking summary must not print click hints:\n{snap}");
    let status = app.snapshot(108, 32)[31].clone();
    assert!(status.contains("Shift+Tab auto-edit") && !status.contains("Ctrl+O"), "status bar hint must be removed: {status}");
    let har_lines: Vec<String> = app.snapshot(108, 32).into_iter().filter(|l| l.contains("● HAR")).collect();
    assert_eq!(har_lines.len(), 1, "intermediate assistant step must not render a HAR header:\n{snap}");
    assert!(har_lines[0].contains("tk/s"), "final assistant step should show stats: {}", har_lines[0]);
    // Click the thinking summary to expand it inline; click again to collapse.
    assert!(!snap.contains("need output"), "thought starts collapsed:\n{snap}");
    let think_row = app.snapshot(108, 32).iter().position(|l| l.contains("Thought")).unwrap();
    app.handle_mouse_click(6, think_row).await;
    let expanded_thought = app.snapshot(108, 32).join("\n");
    assert!(expanded_thought.contains("need output") && !expanded_thought.contains("click to collapse"), "click should expand thinking inline without printing a hint:\n{expanded_thought}");
    let think_row = app.snapshot(108, 32).iter().position(|l| l.contains("Thought")).unwrap();
    app.handle_mouse_click(6, think_row).await;
    let collapsed_thought = app.snapshot(108, 32).join("\n");
    assert!(!collapsed_thought.contains("need output") && !collapsed_thought.contains("click to expand") && collapsed_thought.contains("✶ HAR · Thought"), "second click should collapse thinking without printing a hint:\n{collapsed_thought}");
    // Ctrl+O and Ctrl+T shortcuts are removed: neither changes transcript state.
    app.handle_key(TuiKey::ctrl("t")).await.unwrap();
    assert!(!app.snapshot(108, 32).join("\n").contains("need output"), "Ctrl+T must be inert");
    app.handle_key(TuiKey::ctrl("o")).await.unwrap();
    assert!(!app.snapshot(108, 32).join("\n").contains("line-one"), "Ctrl+O must be inert");
    // Clicking the grouped bash summary expands every command in the group.
    let row = app.snapshot(108, 32).iter().position(|l| l.contains("Ran 2 shell commands")).unwrap();
    app.handle_mouse_click(5, row).await;
    let expanded = app.snapshot(108, 32).join("\n");
    assert!(expanded.contains("line-one") && expanded.contains("line-five") && expanded.contains("/tmp"), "click must expand group output:\n{expanded}");
    assert!(expanded.contains("✓ Run  echo hi"), "expanded group should use Tianshu-style tool cards:\n{expanded}");
    let row = app.snapshot(108, 32).iter().position(|l| l.contains("Ran 2 shell commands")).unwrap();
    app.handle_mouse_click(5, row).await;
    let collapsed = app.snapshot(108, 32).join("\n");
    assert!(!collapsed.contains("line-one"), "second click must collapse group output:\n{collapsed}");
    host.shutdown().await;
}

#[tokio::test]
async fn explore_tools_group_and_mutating_bash_stays_a_card() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.transcript = vec![
        Block::User { text: "inspect".into(), clock: Some("10:00".into()), images: 0 },
        Block::Tool { id: "r1".into(), name: "read_file".into(), args_summary: "src/a.rs".into(), output: "fn a() {}".into(), status: "done".into(), duration_ms: Some(2), started_at: 0, expanded: false },
        Block::Tool { id: "g1".into(), name: "grep".into(), args_summary: "/needle/ · src".into(), output: "src/a.rs:1: fn a() {}".into(), status: "done".into(), duration_ms: Some(4), started_at: 0, expanded: false },
        Block::Tool { id: "m1".into(), name: "bash".into(), args_summary: "$ rm -rf target".into(), output: "removed".into(), status: "done".into(), duration_ms: Some(30), started_at: 0, expanded: false },
    ];
    let snap = app.snapshot(108, 32).join("\n");
    assert!(snap.contains("Searched 1 pattern") && snap.contains("Read 1 file"), "{snap}");
    assert!(!snap.contains("fn a() {}"), "grouped read/search output hides details:\n{snap}");
    assert!(snap.contains("✓ Run  rm -rf target") && snap.contains("removed"), "mutating bash must stay a real card:\n{snap}");
    let row = snap.lines().collect::<Vec<_>>().iter().position(|l| l.contains("Searched 1 pattern")).unwrap();
    app.handle_mouse_click(5, row).await;
    let expanded = app.snapshot(108, 32).join("\n");
    assert!(expanded.contains("src/a.rs:1: fn a() {}") && expanded.contains("✓ Read  src/a.rs"), "{expanded}");
    host.shutdown().await;
}

#[tokio::test]
async fn streaming_thinking_shows_immediate_spinner_tail_and_final_summary() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.now_ms_override = Some(0);
    // The thought row appears as soon as the request starts thinking, before any reasoning delta.
    host.emit(json!({"type": "turn_start"}));
    host.emit(json!({"type": "request_start", "thinking": true}));
    app.tick().await;
    let early = app.snapshot(108, 32);
    let thought = early.iter().find(|l| l.contains("✶ HAR · Thought")).unwrap_or_else(|| panic!("thinking placeholder should appear immediately:\n{}", early.join("\n")));
    assert!(thought.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c)), "thinking placeholder needs a spinner: {thought}");
    assert!(!early.join("\n").contains("Thinking…"), "streaming should use the Thought label:\n{}", early.join("\n"));
    // Reasoning deltas keep the spinner and show only the newest tail rows.
    app.now_ms_override = Some(2500);
    host.emit(json!({"type": "reasoning_delta", "delta": "first thought\nsecond thought\nthird thought\nfourth thought"}));
    app.tick().await;
    let snap = app.snapshot(108, 32).join("\n");
    let thought = snap.lines().find(|l| l.contains("✶ HAR · Thought")).unwrap();
    assert!(thought.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c)) && !thought.contains("Thinking…"), "{thought}");
    assert!(!snap.contains("Ctrl+T"), "{snap}");
    assert!(!snap.contains("first thought"), "streaming thinking should keep only the newest tail rows:\n{snap}");
    assert!(snap.contains("third thought") && snap.contains("fourth thought"), "{snap}");
    app.handle_key(TuiKey::ctrl("t")).await.unwrap();
    let after = app.snapshot(108, 32).join("\n");
    assert!(!after.contains("first thought"), "Ctrl+T must not toggle streaming thinking:\n{after}");
    // Once answer text streams the thinking spinner stops.
    host.emit(json!({"type": "text_delta", "delta": "answer"}));
    app.tick().await;
    let lines = app.snapshot(108, 32);
    let thought = lines.iter().find(|l| l.contains("✶ HAR · Thought")).unwrap();
    assert!(!thought.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c)), "spinner must stop when thinking ends: {thought}");
    // Completion turns the row into the timed summary with lines/chars.
    host.emit(json!({"type": "assistant_message", "message": {"role": "assistant", "content": "answer", "reasoning_content": "first thought\nsecond thought\nthird thought\nfourth thought"}, "latencyMs": 6600, "ttftMs": 1200}));
    app.tick().await;
    let done = app.snapshot(108, 32);
    let thought = done.iter().find(|l| l.contains("✶ HAR · Thought")).unwrap();
    assert!(thought.contains("6.60s") && thought.contains("4 lines") && thought.contains("chars"), "final thought summary missing timing/counts: {thought}");
    assert!(!thought.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c)), "final summary has no spinner: {thought}");
    app.running = false;
    host.shutdown().await;
}

#[tokio::test]
async fn approval_prompt_blocks_tool_and_resolves_with_decision() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    let broker = host.approvals_broker();
    let req = ApprovalRequest {
        tool: "bash".into(), args: json!({"command": "echo ok"}), risk: "exec".into(),
        reason: "approval required in auto-edit mode for exec action".into(), target: "echo ok".into(),
        session_id: app.runtime_id.clone().unwrap(),
    };
    let task = tokio::spawn(async move { broker.approve(req).await.0 });
    for _ in 0..50 {
        app.tick().await;
        if !app.approvals.is_empty() { break; }
        tokio::task::yield_now().await;
    }
    let snap = app.snapshot(108, 32).join("\n");
    assert!(snap.contains("APPROVAL REQUIRED") && snap.contains("bash") && snap.contains("echo ok") && snap.contains("Allow once"), "{snap}");
    app.handle_key(TuiKey::enter()).await.unwrap();
    let decision = task.await.unwrap();
    assert_eq!(decision, ApprovalDecision::AllowOnce);
    assert!(app.approvals.is_empty());
    assert!(!app.snapshot(108, 32).join("\n").contains("APPROVAL REQUIRED"));
    host.shutdown().await;
}

#[tokio::test]
async fn intermediate_thinking_is_archived_for_ctrl_t_and_hidden_from_scrollback() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.transcript = vec![
        Block::User { text: "run command".into(), clock: Some("10:00".into()), images: 0 },
        Block::Assistant { text: String::new(), reasoning: "need shell output".into(), latency_ms: Some(1000), ttft_ms: Some(400), usage: Some(AssistantUsage { input_tokens: 100, output_tokens: 10, reasoning_tokens: 5, cache_hit_rate: 0.0 }), resumed: false },
        Block::Tool { id: "t1".into(), name: "bash".into(), args_summary: "$ echo hi".into(), output: "hi".into(), status: "done".into(), duration_ms: Some(120), started_at: 0, expanded: false },
        Block::Assistant { text: "done".into(), reasoning: String::new(), latency_ms: Some(2000), ttft_ms: Some(800), usage: Some(AssistantUsage { input_tokens: 200, output_tokens: 20, reasoning_tokens: 0, cache_hit_rate: 0.0 }), resumed: false },
    ];
    let lines = app.snapshot(108, 32);
    let snap = lines.join("\n");
    assert!(snap.contains("✶ HAR · Thought") && !snap.contains("click to expand"), "intermediate thinking summary must stay visible without click hints:\n{snap}");
    assert!(!snap.contains("need shell output"), "reasoning starts collapsed:\n{snap}");
    let tool_row = lines.iter().position(|l| l.contains("✓ Run  echo hi") && l.contains("done")).unwrap_or_else(|| panic!("compact tool card missing:\n{snap}"));
    assert!(lines[tool_row + 1].contains("hi"), "single command shows its compact output tail:\n{snap}");
    let har_count = lines.iter().filter(|l| l.contains("● HAR")).count();
    assert_eq!(har_count, 1, "only the final assistant reply should have a HAR header:\n{snap}");
    // Ctrl+T is inert; clicking the summary expands the earlier reasoning inline.
    app.handle_key(TuiKey::ctrl("t")).await.unwrap();
    assert!(!app.snapshot(108, 32).join("\n").contains("need shell output"), "Ctrl+T must be inert");
    let think_row = app.snapshot(108, 32).iter().position(|l| l.contains("Thought")).unwrap();
    app.handle_mouse_click(6, think_row).await;
    let expanded = app.snapshot(108, 32).join("\n");
    assert!(expanded.contains("need shell output") && !expanded.contains("click to collapse"), "click should expand thinking inline without printing a hint:\n{expanded}");
    let think_row = app.snapshot(108, 32).iter().position(|l| l.contains("Thought")).unwrap();
    app.handle_mouse_click(6, think_row).await;
    let collapsed = app.snapshot(108, 32).join("\n");
    assert!(!collapsed.contains("need shell output") && !collapsed.contains("click to expand") && collapsed.contains("✶ HAR · Thought"), "{collapsed}");
    // Ctrl+Y still cycles the palette.
    let before = app.theme_name.clone();
    app.handle_key(TuiKey::ctrl("y")).await.unwrap();
    assert_ne!(app.theme_name, before);
    host.shutdown().await;
}

#[tokio::test]
async fn conversation_tree_opens_and_mouse_click_jumps() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.transcript = vec![
        Block::User { text: "first prompt".into(), clock: Some("10:00".into()), images: 0 },
        Block::Assistant { text: "first answer".into(), reasoning: String::new(), latency_ms: None, ttft_ms: None, usage: None, resumed: false },
        Block::Tool { id: "t1".into(), name: "bash".into(), args_summary: "ls -la".into(), output: "file.txt".into(), status: "done".into(), duration_ms: Some(5), started_at: 0, expanded: false },
        Block::Notice { tone: "info".into(), text: "tool notice".into() },
        Block::Divider { label: "compact".into() },
        Block::User { text: "second prompt".into(), clock: Some("10:01".into()), images: 0 },
        Block::Assistant { text: "second answer".into(), reasoning: String::new(), latency_ms: None, ttft_ms: None, usage: None, resumed: false },
    ];
    app.insert_input("/tree");
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::Tree { .. })));
    let tree_lines = app.snapshot(108, 32);
    let tree_join = tree_lines.join("\n");
    let top = tree_lines.iter().position(|l| l.contains("CONVERSATION TREE")).unwrap();
    let bottom = tree_lines.iter().enumerate().skip(top + 1).find(|(_, l)| l.contains('╰')).map(|(i, _)| i).unwrap();
    let box_join = tree_lines[top..=bottom].join("\n");
    assert!(box_join.contains("first prompt") && box_join.contains("second prompt"), "{box_join}");
    for forbidden in ["first answer", "second answer", "bash", "ls -la", "tool notice", "COMPACT", "NOTE"] {
        assert!(!box_join.contains(forbidden), "tree must list questions only, found {forbidden:?}:\n{box_join}");
    }
    // The frame hugs the two wrapped questions: border + pad + 2 rows + one spare row + footer + border = 7 rows.
    assert_eq!(bottom - top + 1, 7, "tree box should hug its questions with one spare row:\n{tree_join}");
    let footer = tree_lines.iter().position(|l| l.contains("Esc close")).unwrap();
    assert_eq!(footer, bottom - 1, "footer sits on the bottom interior row");
    let last_question = tree_lines.iter().rposition(|l| l.contains("second prompt")).unwrap();
    assert_eq!(last_question + 2, footer, "exactly one spare row between content and footer");
    let row = tree_lines.iter().position(|l| l.contains("second prompt")).unwrap();
    app.handle_mouse_click(12, row).await;
    assert!(app.overlay.is_none(), "clicking a tree entry should jump and close the overlay");
    assert!(app.snapshot(108, 32).join("\n").contains("second prompt"));
    host.shutdown().await;
}

#[tokio::test]
async fn stale_session_route_rebinds_and_model_overlay_works() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    fs::write(home.path().join("config.json"), serde_json::to_string(&base_config()).unwrap()).unwrap();
    fs::write(home.path().join("auth.json"), json!({"providers":{"test":{"apiKey":"sk-test"}}}).to_string()).unwrap();
    let pre = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let stale = pre.store.create(&cwd.path(), "opencode-console-go", "old-model", "", "max", "plan", "core", json!({"system":"OLD SPINE"}), None, None, None, 0).unwrap();
    pre.shutdown().await;
    let host = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let mut app = TuiApp::create(host.clone(), TuiLaunchOptions::default(), init(true)).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Main); assert_eq!(app.runtime_id.as_deref(), Some(stale.id.as_str()));
    let rt = app.runtime.as_ref().unwrap().lock().await;
    assert_eq!(rt.selection.as_ref().unwrap().provider, "test"); assert_eq!(rt.selection.as_ref().unwrap().model, "test-model");
    assert_eq!(rt.meta.provider, "test"); assert_eq!(rt.meta.model, "test-model"); assert!(rt.client.is_some());
    drop(rt);
    app.open_model_overlay(); assert!(matches!(app.overlay, Some(Overlay::Model { .. })));
    let plain = app.snapshot(108, 32).join("\n"); assert!(plain.contains("MODEL DECK") && plain.contains("test/test-model"));
    host.shutdown().await;
}

#[tokio::test]
async fn provider_panel_edit_id_kind_and_delete_confirmation_visible() {
    let mut cfg = base_config();
    cfg["providers"]["zeta"] = json!({"kind":"gemini","label":"Gemini","baseUrl":"https://generativelanguage.googleapis.com","enabled":true,"models":["gemini-2.5-pro"],"modelMeta":{}});
    let (home, _cwd, host, mut app) = setup_app(Some(cfg), &[], true).await;
    app.open_provider_overlay();
    let list = app.snapshot(108, 32).join("\n");
    assert!(list.contains("PROVIDERS") && list.contains("openai-compatible") && list.contains("gemini"));
    app.open_provider_edit_new();
    match &app.overlay { Some(Overlay::ProviderEdit { edit, .. }) => { assert_eq!(edit.kind, "auto"); assert_eq!(edit.base_url, ""); } _ => panic!("expected provider edit") }
    if let Some(Overlay::ProviderEdit { edit, .. }) = &mut app.overlay { edit.field = 0; }
    app.handle_key(TuiKey::right()).await.unwrap();
    match &app.overlay { Some(Overlay::ProviderEdit { edit, .. }) => assert_eq!(edit.kind, "openai-compatible"), _ => panic!() }
    assert!(app.snapshot(108, 32).join("\n").contains("base URL"));
    app.open_provider_edit_existing("test");
    if let Some(Overlay::ProviderEdit { edit, .. }) = &mut app.overlay { edit.base_url = "http://localhost:9000/v1".into(); edit.api_key = "sk-local-key".into(); }
    let edit = match &app.overlay { Some(Overlay::ProviderEdit { edit, .. }) => edit.clone(), _ => panic!() };
    app.save_provider_edit(&edit).await.unwrap();
    assert_eq!(host.config().providers["test"].base_url, "http://localhost:9000/v1");
    assert_eq!(host.config().providers["test"].kind, "openai-compatible");
    let auth: Value = serde_json::from_str(&fs::read_to_string(home.path().join("auth.json")).unwrap()).unwrap();
    assert_eq!(auth["providers"]["test"]["apiKey"], "sk-local-key");
    assert!(matches!(&app.overlay, Some(Overlay::ProviderList { message: Some(m), .. }) if m == "saved test"));
    if let Some(Overlay::ProviderList { index, .. }) = &mut app.overlay { *index = host.config().providers.keys().position(|k| k == "test").unwrap(); }
    app.handle_key(TuiKey::ch("d")).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::ProviderConfirmDelete { .. })));
    let confirm = app.snapshot(108, 32).join("\n");
    for needle in ["REMOVE PROVIDER", "Remove provider \"test\"?", "Cancel", "Remove test", "Enter confirm removal", "↑↓ choose"] { assert!(confirm.contains(needle), "missing {needle} in\n{confirm}"); }
    app.handle_key(TuiKey::down()).await.unwrap();
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(host.config().providers.keys().collect::<Vec<_>>(), vec!["zeta"]);
    assert_eq!(host.config().provider, "zeta"); assert_eq!(host.selection().unwrap().provider, "zeta");
    host.shutdown().await;
}

#[tokio::test]
async fn slash_commands_popup_prompt_templates_and_sessions_delete() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    fs::write(home.path().join("config.json"), serde_json::to_string(&base_config()).unwrap()).unwrap();
    fs::write(home.path().join("auth.json"), json!({"providers":{"test":{"apiKey":"sk-test"}}}).to_string()).unwrap();
    fs::create_dir_all(home.path().join("prompts")).unwrap();
    fs::write(home.path().join("prompts/review.md"), "---\ndescription: Review patch\nargument-hint: <path>\n---\nPlease review $1 with care. Notes: $ARGUMENTS").unwrap();
    let host = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let mut app = TuiApp::create(host.clone(), TuiLaunchOptions::default(), init(true)).await.unwrap();
    let names: Vec<String> = app.all_slash_commands().into_iter().map(|c| c.name).collect();
    for wanted in ["image", "prompt", "mcp", "ext", "provider", "model", "context", "sessions", "review"] { assert!(names.contains(&wanted.to_string()), "missing slash command {wanted}: {names:?}"); }
    app.insert_input("/prov"); app.update_popup();
    let popup = app.popup.as_ref().unwrap(); assert_eq!(popup.kind, "slash"); assert_eq!(popup.matches[0].name, "provider");
    app.clear_input(); app.insert_input("/prompt review src/a.js"); app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.input, "Please review src/a.js with care. Notes: src/a.js");
    app.clear_input();
    // provider overlay from slash command
    app.insert_input("/provider"); app.handle_key(TuiKey::enter()).await.unwrap();
    assert!(matches!(app.overlay, Some(Overlay::ProviderList { .. })));
    app.handle_key(TuiKey::escape()).await.unwrap();
    // create additional sessions and delete one from /sessions with d
    let first_id = app.runtime_id.clone().unwrap();
    app.cmd_new().await.unwrap(); let second_id = app.runtime_id.clone().unwrap();
    app.open_sessions_overlay();
    let snap = app.snapshot(108, 32).join("\n");
    assert!(snap.contains("SESSIONS") && snap.contains("d delete") && snap.contains(&first_id) && snap.contains(&second_id));
    if let Some(Overlay::Sessions { index, entries, .. }) = &mut app.overlay { *index = entries.iter().position(|e| e.id == first_id).unwrap(); }
    app.handle_key(TuiKey::ch("d")).await.unwrap();
    let confirm = app.snapshot(108, 32).join("\n");
    assert!(confirm.contains("DELETE SESSION") && confirm.contains("Delete session") && confirm.contains("Enter confirm deletion"));
    app.handle_key(TuiKey::down()).await.unwrap();
    app.handle_key(TuiKey::enter()).await.unwrap();
    let ids: Vec<String> = host.store.list(true, Some(&host.cwd), None).unwrap().into_iter().map(|m| m.id).collect();
    assert!(!ids.contains(&first_id)); assert!(ids.contains(&second_id));
    host.shutdown().await;
}

#[tokio::test]
async fn mouse_new_session_click_wheel_scroll_shift_tab_and_update_prompt() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    let first_id = app.runtime_id.clone().unwrap();
    // click the + New session button on mouse row 0
    let line0 = app.snapshot(108, 32)[0].clone();
    let col = line0.find("+ New session").unwrap();
    app.handle_mouse_click(col, 0).await;
    let second_id = app.runtime_id.clone().unwrap();
    assert_ne!(first_id, second_id);
    // wheel scroll over a long transcript
    app.transcript = (0..30).map(|i| Block::Assistant { text: format!("reply number {i}\nsecond line of reply {i}\nthird line of reply {i}"), reasoning: String::new(), latency_ms: Some(1000), ttft_ms: None, usage: Some(AssistantUsage { input_tokens: 10, output_tokens: 5, reasoning_tokens: 0, cache_hit_rate: 0.0 }), resumed: true }).collect();
    app.cols = 108; app.rows = 32;
    let before = app.snapshot(108, 32).join("\n");
    app.handle_scroll(3);
    assert!(app.scroll > 0, "wheel up should scroll back");
    let after = app.snapshot(108, 32).join("\n");
    assert!(after.contains("↑") && after.contains("PgUp"), "scroll indicator missing:\n{after}");
    assert_ne!(before, after);
    app.handle_scroll(-3); assert_eq!(app.scroll, 0);
    // Shift+Tab cycles modes; Tab does not
    assert_eq!(app.mode, "auto-edit");
    app.handle_key(TuiKey::shift_tab()).await.unwrap(); assert_eq!(app.mode, "full-auto");
    assert!(app.snapshot(108, 32)[31].contains("Shift+Tab full-auto"));
    app.handle_key(TuiKey::tab()).await.unwrap(); assert_eq!(app.mode, "full-auto");
    app.handle_key(TuiKey::shift_tab()).await.unwrap(); assert_eq!(app.mode, "plan");
    app.handle_key(TuiKey::shift_tab()).await.unwrap(); assert_eq!(app.mode, "suggest");
    app.handle_key(TuiKey::shift_tab()).await.unwrap(); assert_eq!(app.mode, "auto-edit");
    // update prompt appears when a newer release is known and asks the user
    let info = UpdateInfo { current: "0.9.1".into(), latest: Some("0.9.2".into()), update_available: true, release_url: "https://example.invalid/release".into(), error: None, checked_online: true };
    app.set_update_available(info.clone());
    let prompt = app.snapshot(108, 32).join("\n");
    assert!(prompt.contains("UPDATE AVAILABLE") && prompt.contains("0.9.1 → 0.9.2") && prompt.contains("Update now?  [y] Update   [n] Later"));
    app.handle_key(TuiKey::ch("n")).await.unwrap(); assert!(app.update_prompt.is_none());
    assert!(!app.snapshot(108, 32).join("\n").contains("UPDATE AVAILABLE"));
    // next launch/check asks again
    app.set_update_available(info);
    assert!(app.snapshot(108, 32).join("\n").contains("UPDATE AVAILABLE"));
    host.shutdown().await;
}

#[tokio::test]
async fn full_tui_api_configuration_flow_and_transcript_reply_stats() {
    let (base, requests) = start_local_provider().await;
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let host = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let mut app = TuiApp::create(host.clone(), TuiLaunchOptions::default(), init(false)).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Setup);
    assert_eq!(app.onboarding.provider_kind, "auto");
    app.handle_key(TuiKey::down()).await.unwrap(); assert_eq!(app.onboarding.connect_index, 1);
    app.handle_key(TuiKey::paste(&base)).await.unwrap(); assert_eq!(app.onboarding.base_url, base);
    app.handle_key(TuiKey::down()).await.unwrap(); assert_eq!(app.onboarding.connect_index, 2);
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Setup);
    assert_eq!(app.onboarding.setup_step, "models", "{:?}", app.onboarding.error);
    assert_eq!(app.onboarding.resolved_kind.as_deref(), Some("openai-compatible"));
    assert_eq!(app.onboarding.models, vec!["deepseek-local".to_string()], "only DeepSeek models should be kept");
    assert_eq!(app.onboarding.models[0], "deepseek-local");
    assert_eq!(app.onboarding.selected, ["deepseek-local".to_string()].into_iter().collect());
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Ready, "{:?}", app.onboarding.error);
    assert_eq!(host.selection().unwrap().provider_kind, "openai-compatible");
    assert_eq!(host.selection().unwrap().model, "deepseek-local");
    app.handle_key(TuiKey::enter()).await.unwrap(); assert_eq!(app.screen, ScreenKind::Launch);
    app.handle_key(TuiKey::enter()).await.unwrap(); assert_eq!(app.screen, ScreenKind::Main);
    let first_session = app.runtime_id.clone().unwrap();
    assert_eq!(host.selection().unwrap().base_url, base);
    // provider fetch filters to case-insensitive DeepSeek models and reports the count
    app.open_provider_overlay();
    app.handle_key(TuiKey::ch("f")).await.unwrap();
    let provider_snap = app.snapshot(108, 32).join("\n");
    let pid = host.selection().unwrap().provider;
    assert!(provider_snap.contains(&format!("fetched 1 DeepSeek models for {pid}")), "{provider_snap}");
    assert_eq!(host.config().providers[&pid].models, vec!["deepseek-local".to_string()]);
    app.handle_key(TuiKey::escape()).await.unwrap();
    // send prompt through real composer and local HTTP provider
    app.handle_key(TuiKey::paste("hello local")).await.unwrap();
    app.handle_key(TuiKey::enter()).await.unwrap();
    wait_for(&mut app, |a| a.transcript.iter().any(|b| matches!(b, Block::Assistant { text, .. } if text.contains("hello from local server"))), 5000).await;
    let assistant = app.transcript.iter().find_map(|b| if let Block::Assistant { text, reasoning, usage, .. } = b { Some((text.clone(), reasoning.clone(), usage.clone())) } else { None }).unwrap();
    assert!(assistant.0.contains("hello from local server")); assert!(assistant.1.contains("local thought"));
    let usage = assistant.2.unwrap(); assert_eq!(usage.input_tokens, 120); assert_eq!(usage.output_tokens, 6);
    let reqs = requests.lock().unwrap().clone();
    let chat_req = reqs.iter().find(|r| r["method"] == "POST" && r["url"] == "/v1/chat/completions").unwrap();
    assert!(chat_req["headers"]["accept"].as_str().unwrap_or("").contains("text/event-stream"));
    assert_eq!(chat_req["body"]["model"], "deepseek-local"); assert_eq!(chat_req["body"]["stream"], true);
    assert_eq!(chat_req["body"]["messages"].as_array().unwrap().last().unwrap()["content"], "hello local");
    let ledger = app.ledger.as_ref().unwrap(); assert!(ledger.used_tokens > 0);
    let snap = app.snapshot(108, 32).join("\n");
    assert!(app.snapshot(108, 32)[31].contains("ctx "), "status bar: {}", app.snapshot(108, 32)[31]);
    // timing/token/tk/s live in the assistant header; the old stats box is gone
    assert!(snap.contains("120 in / 6 out"), "{snap}");
    assert!(snap.contains("tk/s"), "{snap}");
    assert!(!snap.contains("input 120 tok · output 6 tok"), "old stats box should be removed:\n{snap}");
    // both user and AI messages stay on the left
    let snap_lines = app.snapshot(108, 32);
    assert!(snap_lines.iter().skip(2).any(|l| l.contains("YOU")), "user header missing:\n{}", snap_lines.join("\n"));
    let user_line = snap_lines.iter().skip(2).find(|l| l.contains("hello local")).unwrap_or_else(|| panic!("user text line missing:\n{}", snap_lines.join("\n"))).clone();
    let leading = user_line.chars().take_while(|c| *c == ' ').count();
    assert!(leading <= 2 && user_line.trim_start().starts_with('▌'), "user bubble bar must be on the left: {user_line:?}");
    assert!(!user_line.trim_start().trim_start_matches('▌').contains('▌'), "user bubble must not have a right bar: {user_line:?}");
    let user_header = snap_lines.iter().skip(2).find(|l| l.contains("YOU")).unwrap();
    assert_eq!(user_header.chars().take_while(|c| *c == ' ').count(), leading, "YOU bar should align with user bubble bar: {user_header:?}");
    assert!(user_header.trim_start().starts_with('▌'), "YOU bar should be on the left: {user_header:?}");
    assert!(string_width(&user_line) < 40, "short user bubble should shrink to its text, got width {}", string_width(&user_line));
    let ai_line = app.snapshot(108, 32).into_iter().find(|l| l.contains("hello from local server")).expect("ai line");
    let ai_leading = ai_line.chars().take_while(|c| *c == ' ').count();
    assert!(ai_leading <= 4, "assistant reply should be left aligned: {ai_line:?}");
    let ai_row = app.snapshot(108, 32).iter().position(|l| l.contains("hello from local server")).expect("ai row");
    let ansi_full = app.snapshot_ansi(108, 32, "truecolor");
    let ai_ansi_line = ansi_full.split("\r\n").nth(ai_row).expect("ai ansi line");
    assert!(ai_ansi_line.contains("48;2;5;8;13"), "assistant text should sit on the main background: {ai_ansi_line}");
    assert!(!ai_ansi_line.contains("48;2;8;16;25") && !ai_ansi_line.contains("48;2;13;34;56"), "assistant text must not have a separate reply/code background: {ai_ansi_line}");
    // context bar: bracketed block bar with solid fill / dithered remainder and a percentage
    let win = app.current_context_window();
    app.ledger.as_mut().unwrap().used_tokens = (win / 2) as usize;
    let ansi = app.snapshot_ansi(108, 32, "truecolor");
    let last_line = ansi.lines().last().unwrap();
    let last_plain = app.snapshot(108, 32)[31].clone();
    assert!(last_plain.contains(&format!("● model: {pid}/deepseek-local")) && last_plain.contains("high") && last_plain.contains("ctx ["), "model must stay permanently on the right: {last_plain}");
    assert!(!last_plain.contains("Shift+Tab auto-edit  · "), "left status must not show a model toast: {last_plain}");
    assert!(last_plain.contains("50.0%"), "context percentage missing: {last_plain}");
    assert!(last_plain.contains('█') && last_plain.contains('░') && last_plain.contains('[') && last_plain.contains(']'), "block context bar missing: {last_plain}");
    assert!(last_plain.matches('█').count() >= 3 && last_plain.matches('░').count() >= 3, "expected solid/dithered halves: {last_plain}");
    assert!(!last_line.contains("48;2;60;230;196;48;2;10;17;26m●"), "old dot bar should be replaced: {last_line}");
    // restart same home/cwd: launch screen -> Enter resumes the same session with transcript + stats box
    host.shutdown().await;
    let host2 = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let mut app2 = TuiApp::create(host2.clone(), TuiLaunchOptions::default(), init(false)).await.unwrap();
    assert_eq!(app2.screen, ScreenKind::Launch);
    app2.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app2.screen, ScreenKind::Main); assert_eq!(app2.runtime_id.as_deref(), Some(first_session.as_str()));
    let resumed = app2.snapshot(108, 32).join("\n");
    assert!(resumed.contains("hello from local server"), "{resumed}");
    assert!(resumed.contains("120 in / 6 out"), "{resumed}");
    assert!(!resumed.contains("input 120 tok · output 6 tok"), "{resumed}");
    app2.open_model_overlay(); assert!(matches!(app2.overlay, Some(Overlay::Model { .. }))); app2.overlay = None;
    app2.handle_key(TuiKey::ctrl("n")).await.unwrap();
    assert_ne!(app2.runtime_id.as_deref(), Some(first_session.as_str()));
    assert!(app2.transcript.is_empty());
    host2.shutdown().await;
}

async fn wait_for<F: FnMut(&TuiApp) -> bool>(app: &mut TuiApp, mut pred: F, timeout_ms: u64) {
    let start = std::time::Instant::now();
    loop {
        app.tick().await;
        if pred(app) { return; }
        if start.elapsed() > Duration::from_millis(timeout_ms) { panic!("timed out waiting; transcript blocks={} snapshot:\n{}", app.transcript.len(), app.snapshot(108, 32).join("\n")); }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn start_local_provider() -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap(); let addr = listener.local_addr().unwrap();
    let requests: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let req_clone = requests.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break; };
            let requests = req_clone.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new(); let mut buf = [0u8; 4096];
                loop {
                    match stream.read(&mut buf).await { Ok(0) => break, Ok(n) => { raw.extend_from_slice(&buf[..n]);
                        if let Some(hdr_end) = find_bytes(&raw, b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&raw[..hdr_end]).to_string(); let mut len = 0usize;
                            for line in head.lines().skip(1) { if let Some((k, v)) = line.split_once(':') { if k.eq_ignore_ascii_case("content-length") { len = v.trim().parse().unwrap_or(0); } } }
                            if raw.len() >= hdr_end + 4 + len { break; }
                        }
                    }, Err(_) => break }
                }
                let Some(hdr_end) = find_bytes(&raw, b"\r\n\r\n") else { return; };
                let head = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
                let mut lines = head.lines(); let req_line = lines.next().unwrap_or(""); let mut parts = req_line.split_whitespace(); let method = parts.next().unwrap_or(""); let url = parts.next().unwrap_or("");
                let mut headers = serde_json::Map::new(); for line in lines { if let Some((k, v)) = line.split_once(':') { headers.insert(k.to_lowercase(), json!(v.trim())); } }
                let body: Value = serde_json::from_slice(raw.get(hdr_end + 4..).unwrap_or(&[])).unwrap_or(Value::Null);
                requests.lock().unwrap().push(json!({"method": method, "url": url, "headers": headers, "body": body}));
                let body_str = if method == "GET" && url == "/v1/models" { json!({"object":"list","data":[{"id":"embedding-model"},{"id":"local-model"},{"id":"deepseek-local"}]}).to_string() }
                else if method == "POST" && url == "/v1/chat/completions" {
                    let sse = [json!({"choices":[{"delta":{"reasoning_content":"local thought"}}]}), json!({"choices":[{"delta":{"content":"hello from local server"}}]}), json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":120,"completion_tokens":6,"prompt_tokens_details":{"cached_tokens":60}}})].iter().map(|v| format!("data: {v}\n\n")).collect::<String>() + "data: [DONE]\n\n";
                    sse
                } else { json!({"error":{"message":"not found"}}).to_string() };
                let ctype = if url.contains("chat/completions") { "text/event-stream" } else { "application/json" };
                let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body_str}", body_str.len());
                let _ = stream.write_all(resp.as_bytes()).await; let _ = stream.flush().await;
            });
        }
    });
    (format!("http://127.0.0.1:{}/v1", addr.port()), requests)
}
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> { haystack.windows(needle.len()).position(|w| w == needle) }

#[tokio::test]
async fn gateway_route_shows_one_time_capability_notice() {
    let cfg = json!({
        "provider": "test", "model": "deepseek-v4.1-flash", "mode": "auto-edit", "theme": "abyss", "toolPack": "core",
        "providers": {"test": {"kind": "anthropic-compatible", "label": "Gateway", "baseUrl": "https://opencode.ai/inference/go", "enabled": true, "models": ["deepseek-v4.1-flash"]}}
    });
    let (_home, _cwd, host, mut app) = setup_app(Some(cfg), &[], true).await;
    assert_eq!(app.screen, ScreenKind::Main);
    let notices: Vec<String> = app.transcript.iter().filter_map(|b| if let hardeep::tui::Block::Notice { text, .. } = b { Some(text.clone()) } else { None }).collect();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].contains("test/deepseek-v4.1-flash") && notices[0].contains("capability degraded"), "{}", notices[0]);
    assert!(notices[0].contains("prefix continuation falls back to a user"), "{}", notices[0]);
    // The warning is emitted once per launch, not on every session switch.
    app.announce_route_capabilities();
    let count = app.transcript.iter().filter(|b| matches!(b, hardeep::tui::Block::Notice { .. })).count();
    assert_eq!(count, 1);
    host.shutdown().await;
}


#[tokio::test]
async fn cjk_input_keeps_ime_gutter_and_fixed_composer_border() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], false).await;
    app.now_ms_override = Some(0);
    app.focus_composer();
    let check = |app: &TuiApp, width: usize, border_col: usize| {
        let sc = app.render_screen(width, 32);
        let lines = sc.to_lines();
        assert_eq!(lines.len(), 32);
        for line in &lines {
            assert!(string_width(line) <= width, "line overflow at {width} cols: {line:?}");
        }
        let rows: Vec<&String> = lines.iter().filter(|l| l.contains('│')).collect();
        assert!(!rows.is_empty(), "composer border rows missing");
        for row in rows {
            assert!(row.ends_with('│'), "right border must stay the final cell: {row:?}");
            assert_eq!(string_width(row), border_col + 1, "right border moved off column {border_col}: {row:?}");
            if row.contains('\u{4e2d}') {
                let content_w = string_width(row.trim_end_matches('│').trim_end());
                assert!(border_col - content_w >= 12, "IME preedit gutter collapsed to {} cells: {row:?}", border_col - content_w);
            }
        }
        let anchor = sc.cursor_anchor.expect("IME anchor must be exposed while input is focused");
        assert!(anchor.0 + 12 <= border_col, "caret must stay at least the preedit gutter away from the border: {anchor:?} vs {border_col}");
    };
    // Launch composer: panel_w=84, px=12 -> right border at column 95.
    for n in [1usize, 7, 20, 33, 34, 40, 60, 120] {
        app.clear_input();
        app.insert_input(&"\u{4e2d}".repeat(n));
        check(&app, 108, 95);
    }
    app.clear_input();
    app.handle_key(TuiKey::enter()).await.unwrap();
    app.now_ms_override = Some(0);
    // Main composer: x0=2, main_w=104 -> right border at column 105.
    for n in [1usize, 7, 20, 44, 45, 49, 50, 60, 120] {
        app.clear_input();
        app.insert_input(&"\u{4e2d}".repeat(n));
        check(&app, 108, 105);
    }
    host.shutdown().await;
}

#[tokio::test]
async fn ime_anchor_is_parked_at_the_caret_while_cursor_blinks_off() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], false).await;
    app.now_ms_override = Some(0);
    app.focus_composer();
    app.insert_input("\u{53f8}\u{673a}\u{54e6}\u{554a}\u{98de}\u{673a}\u{54e6}\u{5565}\u{5730}");
    let launch = app.render_screen(108, 32);
    let launch_anchor = launch.cursor_anchor.expect("launch IME anchor");
    assert_eq!(launch.cursor, Some(launch_anchor));
    app.now_ms_override = Some(INPUT_BLINK_MS);
    app.force_redraw = false;
    app.tick().await;
    let launch_off = app.render_screen(108, 32);
    assert!(launch_off.cursor.is_none(), "caret must hide during blink-off");
    assert_eq!(launch_off.cursor_anchor, Some(launch_anchor), "hidden IME anchor must stay parked at the caret");
    app.now_ms_override = Some(0);
    app.tick().await;
    assert_eq!(app.render_screen(108, 32).cursor, Some(launch_anchor));
    // Main composer: keep the hardware cursor parked on the input row, never
    // on the bottom-right/status cell after a hidden frame repaint.
    app.clear_input();
    app.handle_key(TuiKey::enter()).await.unwrap();
    app.now_ms_override = Some(0);
    app.insert_input("\u{53f8}\u{673a}\u{54e6}\u{554a}\u{98de}\u{673a}\u{54e6}\u{5565}\u{5730}");
    let main = app.render_screen(108, 32);
    let main_anchor = main.cursor_anchor.expect("main IME anchor");
    assert_eq!(main.cursor, Some(main_anchor));
    assert_eq!(main_anchor.1, 30, "IME anchor must be on the composer row, not the status bar: {main_anchor:?}");
    assert!(main_anchor.0 < 105, "IME anchor must stay inside the composer border: {main_anchor:?}");
    app.now_ms_override = Some(INPUT_BLINK_MS);
    app.force_redraw = false;
    app.tick().await;
    let main_off = app.render_screen(108, 32);
    assert!(main_off.cursor.is_none(), "caret must hide during blink-off");
    assert_eq!(main_off.cursor_anchor, Some(main_anchor), "hidden IME anchor must stay parked at the main caret");
    app.now_ms_override = Some(0);
    app.tick().await;
    assert_eq!(app.render_screen(108, 32).cursor, Some(main_anchor));
    host.shutdown().await;
}

#[tokio::test]
async fn bash_exit_meta_follows_the_truncation_line_with_four_spaces() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.now_ms_override = Some(0);
    let output = format!("{}\n\n[exit 0 · 43ms · sandbox seatbelt · network off]", (1..=10).map(|i| format!("line-{i}")).collect::<Vec<_>>().join("\n"));
    app.transcript = vec![Block::Tool { id: "b1".into(), name: "bash".into(), args_summary: "$ long command".into(), output, status: "done".into(), duration_ms: Some(43), started_at: 0, expanded: false }];
    let lines = app.snapshot(108, 32);
    let trunc = lines.iter().find(|l| l.contains("… +8 lines")).unwrap_or_else(|| panic!("truncation line missing:\n{}", lines.join("\n")));
    assert!(trunc.contains("… +8 lines    [exit 0 · 43ms · sandbox seatbelt · network off]"), "exit meta must follow the truncation line after four spaces: {trunc:?}");
    let collapsed = lines.join("\n");
    assert!(!collapsed.contains("line-9") && !collapsed.contains("line-10"), "collapsed Run cards must hide the raw output tail:\n{collapsed}");
    assert!(!lines.iter().any(|l| l.trim() == "[exit 0 · 43ms · sandbox seatbelt · network off]"), "exit meta must not remain as a separate line:\n{collapsed}");
    if let Some(Block::Tool { expanded, .. }) = app.transcript.first_mut() { *expanded = true; }
    let expanded = app.snapshot(108, 32).join("\n");
    assert!(expanded.contains("line-9") && expanded.contains("line-10"), "expanded Run card must reveal the full output:\n{expanded}");
    // Short runs keep the footer on the last output line with the same four-space gap.
    app.transcript = vec![Block::Tool { id: "b2".into(), name: "bash".into(), args_summary: "$ echo hi".into(), output: "hi\n\n[exit 0 · 43ms · sandbox seatbelt · network off]".into(), status: "done".into(), duration_ms: Some(43), started_at: 0, expanded: false }];
    let short = app.snapshot(108, 32).join("\n");
    assert!(short.contains("⎿  hi    [exit 0 · 43ms · sandbox seatbelt · network off]"), "short run footer should follow its output after four spaces:\n{short}");
    host.shutdown().await;
}


#[tokio::test]
async fn context_overlay_is_a_concise_summary_without_debug_counters() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.now_ms_override = Some(0);
    app.ledger = Some(Ledger {
        window: 1_000_000, usable: 800_000, reserve: 200_000,
        system_tokens: 696, tool_tokens: 2_050, fold_tokens: 1_460, tail_tokens: 147_000,
        raw_used_tokens: 350_000, used_tokens: 151_000, saved_tokens: 199_000,
        ratio: 151_000.0 / 800_000.0,
        thresholds: LedgerThresholds { compact_at: 0.68, critical_at: 0.86, target: 0.32, defer_growth: 0.08, cache_aware: true },
        counts: LedgerCounts { folds: 2, folded_messages: 150, ..Default::default() },
        folds: vec![
            FoldInfo { id: "fold_01_1480d2".into(), kind: "fold".into(), from: 0, to: 144, cache_hit: false, mode: "summary".into(), tokens: 830 },
            FoldInfo { id: "fold_02_b033fa".into(), kind: "fold".into(), from: 145, to: 149, cache_hit: false, mode: "summary".into(), tokens: 545 },
        ],
        last_request_cost_usd: Some(0.001657), last_cache_saved_usd: Some(0.028864), pricing_period: Some("off-peak".into()),
        compacted: true, deferred: false,
        fold_breakeven_hit: Some(0.05), token_scale: Some(1.064), token_scale_samples: Some(203),
        outbound_reasoning_tokens: 62_900, reasoning_ratio: 0.415,
        prefix_hash: Some("7141e5790b3f9b009317eaab".into()), stable_prefix_hash: Some("e56ee76e39b69b009317eaab".into()),
        summary: Some(Default::default()),
        ..Default::default()
    });
    app.open_context_overlay().await;
    let lines = app.snapshot(108, 32);
    let snap = lines.join("\n");
    for needle in ["CONTEXT TIDE", "Context   [", "18.9% · 151k / 800k usable", "Window", "fold at 544k", "Saved", "350k → 151k · 199k saved (56.9%)",
        "Prompt", "system 696 · tools 2.05k · history 1.46k · recent 147k", "History", "150 messages summarized · 2 checkpoints · 1.46k summary",
        "Cost", "$0.001657 (off-peak) · cache saved $0.028864"] {
        assert!(snap.contains(needle), "concise context overlay missing {needle:?}:\n{snap}");
    }
    for removed in ["tiers this request", "waterfall:", "compaction ran before this request", "chronicle fold_01_1480d2", "raw 1-145",
        "summary work:", "token calibration:", "reasoning replay:", "warm-hold break-even", "stable prefix hash:", "request hash:"] {
        assert!(!snap.contains(removed), "context overlay must hide debug detail {removed:?}:\n{snap}");
    }
    // The panel should hug its content (one blank row before the footer), not stay at the 28-row generic height.
    let cost_row = lines.iter().position(|l| l.contains("Cost")).unwrap();
    let footer_row = lines.iter().position(|l| l.contains("Esc close")).unwrap();
    assert!(footer_row > cost_row && footer_row - cost_row <= 3, "context panel has too much empty space: cost {cost_row}, footer {footer_row}\n{snap}");
    host.shutdown().await;
}

#[tokio::test]
async fn fetch_card_omits_duplicate_url_and_tools_have_blank_separators() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.now_ms_override = Some(0);
    let url = "https://example.com/feed.json";
    let fetch_output = format!("URL: {url}\nStatus: 200\nContent-Type: application/json\nVia: direct\n{{\"ok\":true}}");
    app.transcript = vec![
        Block::Tool { id: "b1".into(), name: "bash".into(), args_summary: "$ echo one".into(), output: "one\n\n[exit 0 · 12ms · sandbox seatbelt · network off]".into(), status: "done".into(), duration_ms: Some(12), started_at: 0, expanded: false },
        Block::Tool { id: "f1".into(), name: "web_fetch".into(), args_summary: url.into(), output: fetch_output, status: "done".into(), duration_ms: Some(80), started_at: 0, expanded: false },
        Block::Assistant { text: "done".into(), reasoning: String::new(), latency_ms: Some(100), ttft_ms: Some(50), usage: None, resumed: false },
    ];
    let lines = app.snapshot(108, 32);
    let snap = lines.join("\n");
    assert_eq!(snap.matches(url).count(), 1, "fetch card must not repeat the URL under the header:\n{snap}");
    assert!(snap.contains("✓ Fetch  https://example.com/feed.json") && snap.contains("Status: 200") && snap.contains("… +2 lines"), "{snap}");
    let run_row = lines.iter().position(|l| l.contains("✓ Run  echo one")).unwrap();
    let fetch_row = lines.iter().position(|l| l.contains("✓ Fetch")).unwrap();
    assert!(fetch_row > run_row + 1, "tools must not be adjacent:\n{snap}");
    assert!(lines[run_row + 1..fetch_row].iter().any(|l| l.trim().is_empty()), "blank line missing between Run and Fetch:\n{snap}");
    // A different final URL (redirect / Jina) is still shown.
    app.transcript = vec![Block::Tool { id: "f2".into(), name: "web_fetch".into(), args_summary: "https://example.com/start".into(), output: "URL: https://example.com/final\nStatus: 200\nContent-Type: text/html\nVia: jina\nbody".into(), status: "done".into(), duration_ms: Some(90), started_at: 0, expanded: false }];
    let redirect = app.snapshot(108, 32).join("\n");
    assert!(redirect.contains("https://example.com/start") && redirect.contains("URL: https://example.com/final"), "{redirect}");
    host.shutdown().await;
}

#[tokio::test]
async fn compact_command_writes_centered_adaptive_divider() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], true).await;
    app.now_ms_override = Some(0);
    app.handle_slash("/compact").await.unwrap();
    app.handle_key(TuiKey::escape()).await.unwrap();
    assert!(matches!(app.transcript.last(), Some(Block::Divider { label }) if label == "compact"), "compact divider missing: {:?}", app.transcript.last());
    for (cols, rows) in [(108usize, 32usize), (80usize, 24usize)] {
        let lines = app.snapshot(cols, rows);
        let divider = lines.iter().find(|l| l.contains("compact") && l.contains('-')).unwrap_or_else(|| panic!("divider line missing at {cols}x{rows}:\n{}", lines.join("\n"))).trim();
        let parts: Vec<&str> = divider.split("compact").collect();
        assert_eq!(parts.len(), 2, "divider should contain one compact label: {divider:?}");
        assert!(parts[0].chars().all(|c| c == '-') && parts[1].chars().all(|c| c == '-'), "divider must use dashes: {divider:?}");
        let (left, right) = (parts[0].len(), parts[1].len());
        assert_eq!(left + 7 + right, cols - 4, "divider must span the chat width at {cols} cols");
        assert!(left.abs_diff(right) <= 1, "divider must stay centered/symmetric: {left} vs {right}");
    }
    host.shutdown().await;
}

#[tokio::test]
async fn composer_cursor_shows_only_when_input_box_is_focused() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], false).await;
    app.now_ms_override = Some(0);
    // Launch screen starts unfocused: no cursor until the input box is clicked or typed into.
    let initial = app.render_screen(108, 32);
    assert!(initial.cursor.is_none() && initial.cursor_anchor.is_none(), "launch cursor should be hidden before focus");
    app.handle_mouse_click(1, 1).await;
    assert!(app.render_screen(108, 32).cursor.is_none(), "clicking outside the launch composer must not focus it");
    let (bx, by, _bw, _bh) = app.launch_composer_rect();
    app.handle_mouse_click(bx + 5, by + 3).await;
    assert!(app.render_screen(108, 32).cursor.is_some(), "clicking the launch composer should show the cursor");
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Main);
    // Clicking the transcript blurs the composer and hides the cursor.
    app.handle_mouse_click(10, 10).await;
    assert!(app.render_screen(108, 32).cursor.is_none(), "clicking outside the main composer should hide the cursor");
    // Clicking the composer focuses it again.
    let lines = app.snapshot(108, 32);
    let input_row = lines.iter().rposition(|l| l.contains("Ask anything")).expect("main composer placeholder");
    app.handle_mouse_click(10, input_row).await;
    assert!(app.render_screen(108, 32).cursor.is_some(), "clicking the main composer should show the cursor");
    // Typing while blurred also focuses the composer so the caret is visible.
    app.handle_mouse_click(10, 10).await;
    assert!(app.render_screen(108, 32).cursor.is_none());
    app.handle_key(TuiKey::ch("x")).await.unwrap();
    assert!(app.input.ends_with('x') && app.render_screen(108, 32).cursor.is_some(), "typing should focus the composer");
    host.shutdown().await;
}
