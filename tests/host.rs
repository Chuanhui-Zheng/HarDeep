use std::sync::Arc;
use hardeep::core::*;
use hardeep::host::*;
use hardeep::provider::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use tempfile::TempDir;

async fn setup_host(config: Option<Value>, workspace: &[(&str, &str)], trusted: bool, mut options: HostOptions) -> (Arc<Host>, TempDir, TempDir) {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    if let Some(cfg) = config { fs::write(home.path().join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap(); }
    for (rel, content) in workspace { let p = cwd.path().join(rel); if let Some(parent) = p.parent() { fs::create_dir_all(parent).unwrap(); } fs::write(p, content).unwrap(); }
    options.home = Some(home.path().to_path_buf()); options.cwd = Some(cwd.path().to_path_buf()); options.trusted = Some(trusted);
    let host = Host::create(options).await.unwrap();
    (host, home, cwd)
}
fn provider_config() -> Value {
    json!({"providers": {"p": {"kind":"openai-compatible","label":"P","baseUrl":"https://example.invalid/v1","models":["m"],"enabled":true}}, "provider":"p", "model":"m"})
}

#[tokio::test]
async fn fresh_config_never_injects_a_provider_or_model() {
    let cfg = normalize_config(&json!({}));
    assert_eq!(cfg.tool_pack, "all"); assert_eq!(cfg.schema, CONFIG_SCHEMA);
    assert!(cfg.providers.is_empty()); assert_eq!(cfg.provider, ""); assert_eq!(cfg.model, "");
    let legacy = normalize_config(&json!({"schema": 1, "toolPack": "core"}));
    assert_eq!(legacy.tool_pack, "all"); assert_eq!(legacy.schema, CONFIG_SCHEMA);
    let selective = normalize_config(&json!({"schema": 1, "toolPack": "core+web_fetch"}));
    assert_eq!(selective.tool_pack, "core+web_fetch"); assert_eq!(selective.schema, CONFIG_SCHEMA);
    let explicit_core = normalize_config(&json!({"schema": CONFIG_SCHEMA, "toolPack": "core"}));
    assert_eq!(explicit_core.tool_pack, "core");
    assert_eq!(cfg.exec.max_steps, 0, "Pi-style loop has no fixed default step cap");
    let migrated = normalize_config(&json!({"schema": 2, "exec": {"maxSteps": 48, "verifierRounds": 2}}));
    assert_eq!(migrated.exec.max_steps, 0, "old persisted 48-step default must migrate to unlimited");
    assert_eq!(migrated.schema, CONFIG_SCHEMA);
    let explicit_cap = normalize_config(&json!({"schema": CONFIG_SCHEMA, "exec": {"maxSteps": 96}}));
    assert_eq!(explicit_cap.exec.max_steps, 96);
    let mut legacy_raw = json!({"schema": 1, "toolPack": "core"});
    let updated = set_config_value(&mut legacy_raw, "toolPack", json!("core")).unwrap();
    assert_eq!(updated.tool_pack, "core"); assert_eq!(updated.schema, CONFIG_SCHEMA);
    assert!(resolve_selection(&cfg, None, None, None, None).is_none());
    assert!(enabled_model_entries(&cfg).is_empty());
    let (host, _home, _cwd) = setup_host(None, &[], false, HostOptions::default()).await;
    assert!(host.selection().is_none()); assert!(host.client().is_none());
    assert!(host.config().providers.is_empty());
    assert_eq!(host.new_session(None).await.err().unwrap().code, "NO_PROVIDER");
    let bp = hardeep::commands::build_blueprint(&host);
    assert_eq!(bp["provider"]["configured"], false); assert_eq!(bp["provider"]["id"], Value::Null); assert_eq!(bp["models"].as_array().unwrap().len(), 0);
    let text = hardeep::commands::format_blueprint(&bp);
    assert!(text.to_lowercase().contains("no provider configured"));
    let report = hardeep::commands::build_doctor_report(&host, false).await;
    assert_eq!(report["ok"], false);
    assert!(report["checks"].as_array().unwrap().iter().any(|c| c["id"] == "provider" && c["status"] == "fail"));
    assert!(!report["checks"].as_array().unwrap().iter().any(|c| c["detail"].as_str().unwrap_or("").contains("DeepSeek")));
    host.shutdown().await;
}

#[tokio::test]
async fn setup_providers_models_keys_and_removal() {
    let (host, home, _cwd) = setup_host(None, &[], false, HostOptions::default()).await;
    assert_eq!(PROVIDER_KINDS, ["auto", "openai-compatible", "anthropic-compatible", "deepseek", "gemini"]);
    let sel = host.save_setup("deepseek", "deepseek", "https://api.deepseek.com/", "sk-saved-secret-1234", &["deepseek-flash".into(), "deepseek-v4-pro".into()], Some("deepseek-v4-pro"), Some("high"), None, None).await.unwrap();
    assert_eq!((sel.provider.as_str(), sel.provider_kind.as_str(), sel.model.as_str(), sel.effort.as_str()), ("deepseek", "deepseek", "deepseek-v4-pro", "high"));
    assert_eq!(host.resolve_key("deepseek"), "sk-saved-secret-1234");
    assert_eq!(host.store.list(false, Some(&host.cwd), None).unwrap().len(), 0);
    let auth: Value = serde_json::from_str(&fs::read_to_string(home.path().join("auth.json")).unwrap()).unwrap();
    assert_eq!(auth["providers"]["deepseek"]["apiKey"], "sk-saved-secret-1234");
    let cfg: Value = serde_json::from_str(&fs::read_to_string(home.path().join("config.json")).unwrap()).unwrap();
    assert_eq!(cfg["providers"]["deepseek"]["baseUrl"], "https://api.deepseek.com");
    assert_eq!(cfg["providers"]["deepseek"]["models"], json!(["deepseek-flash", "deepseek-v4-pro"]));
    assert_eq!(cfg["providers"].as_object().unwrap().keys().collect::<Vec<_>>(), vec!["deepseek"]);
    host.update_provider("claude", Some("anthropic-compatible"), None, Some("https://api.anthropic.com"), Some("ak-test-1234"), false, None, Some(vec!["claude-sonnet-4-5".into()]), None).await.unwrap();
    let mut keys: Vec<String> = host.config().providers.keys().cloned().collect(); keys.sort();
    assert_eq!(keys, vec!["claude", "deepseek"]);
    assert_eq!(host.config().providers["claude"].label, "Anthropic-compatible");
    let rt = host.new_session(None).await.unwrap();
    { let mut r = rt.lock().await; r.set_model(Some("claude"), Some("claude-sonnet-4-5"), Some("high")).await.unwrap(); assert_eq!(r.meta.provider, "claude"); assert_eq!(r.selection.as_ref().unwrap().provider_kind, "anthropic-compatible"); }
    host.set_model_config("claude", "claude-sonnet-4-5", "high").unwrap();
    assert_eq!(host.config().model, "claude-sonnet-4-5");
    host.remove_provider("claude").await.unwrap();
    assert_eq!(host.config().provider, "deepseek"); assert_eq!(host.config().model, "deepseek-flash"); assert_eq!(host.resolve_key("claude"), "");
    host.remove_provider("deepseek").await.unwrap();
    assert!(host.config().providers.is_empty()); assert!(host.selection().is_none());
    host.shutdown().await;
}

#[tokio::test]
async fn key_precedence_and_overrides() {
    let (host, home, _cwd) = setup_host(Some(provider_config()), &[], true, HostOptions { api_key: Some("flag-key".into()), provider: Some("p".into()), ..Default::default() }).await;
    fs::write(home.path().join("auth.json"), json!({"providers":{"p":{"apiKey":"auth-key"}}}).to_string()).unwrap();
    assert_eq!(host.resolve_key("p"), "flag-key");
    host.shutdown().await;
    let (host, home, _cwd) = setup_host(Some(provider_config()), &[], true, HostOptions::default()).await;
    fs::write(home.path().join("auth.json"), json!({"providers":{"p":{"apiKey":"auth-key"}}}).to_string()).unwrap();
    assert_eq!(host.resolve_key("p"), "auth-key");
    host.shutdown().await;
    let mut env = BTreeMap::new(); env.insert("HARDEEP_P_API_KEY".to_string(), "env-key".to_string());
    let (host, _home, _cwd) = setup_host(Some(provider_config()), &[], true, HostOptions { env: Some(env), ..Default::default() }).await;
    assert_eq!(host.resolve_key("p"), "env-key");
    host.shutdown().await;
    // overrides derive provider without inventing a default vendor
    let empty = normalize_config(&json!({}));
    assert!(empty.providers.is_empty());
    let (host, _home, _cwd) = setup_host(None, &[], true, HostOptions { provider: Some("lab".into()), model: Some("model-x".into()), base_url: Some("http://localhost:8080/v1".into()), kind: Some("openai-compatible".into()), ..Default::default() }).await;
    assert_eq!(host.config().provider, "lab"); assert_eq!(host.config().model, "model-x");
    assert_eq!(host.config().providers["lab"].base_url, "http://localhost:8080/v1");
    assert_eq!(host.config().providers["lab"].kind, "openai-compatible");
    host.shutdown().await;
    let existing = normalize_config(&json!({"providers":{"deepseek":{}}})).providers;
    assert_eq!(derive_provider_id("https://api.deepseek.com", "deepseek", &BTreeMap::new()), "deepseek");
    assert_eq!(derive_provider_id("https://api.deepseek.com", "deepseek", &existing), "deepseek2");
}

#[tokio::test]
async fn host_wiring_trust_memory_goals_compact_workflows() {
    let (host, _home, cwd) = setup_host(Some(provider_config()), &[("HARDEEP.md", "project rule")], false, HostOptions::default()).await;
    assert!(!host.trusted());
    assert!(host.mcp().status().is_empty());
    assert!(host.selection().is_some());
    host.trust_current_workspace().await.unwrap();
    assert!(host.trusted());
    assert!(host.instructions_text.lock().unwrap().contains("project rule"));
    host.memory.add("prefer small diffs", "project", &[], Some(&cwd.path()), &host.home).unwrap();
    let entries = host.memory.list(Some(&host.cwd), &host.home, "", true).unwrap();
    assert_eq!(entries.len(), 1);
    let rt = host.new_session(None).await.unwrap();
    let sid = rt.lock().await.id.clone();
    let goal = host.goals.set(&sid, "ship it", 0, Some(3)).unwrap();
    assert_eq!(goal.status, "active");
    let _ledger = host.compact(&rt).await.unwrap();
    let workflows = host.workflows.lock().unwrap().list();
    assert!(workflows.iter().any(|w| w.name == "review"));
    host.untrust_current_workspace().await.unwrap();
    assert!(!host.trusted());
    assert_eq!(rt.lock().await.mode, "plan");
    host.shutdown().await;
}

#[tokio::test]
async fn session_runtime_stale_route_falls_back_and_rebinds() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    fs::write(home.path().join("config.json"), serde_json::to_string(&provider_config()).unwrap()).unwrap();
    fs::write(home.path().join("auth.json"), json!({"providers":{"test":{"apiKey":"sk-test"},"p":{"apiKey":"sk-test"}}}).to_string()).unwrap();
    let pre = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), ..Default::default() }).await.unwrap();
    let stale = pre.store.create(&cwd.path(), "opencode-console-go", "old-model", "", "max", "plan", "core", json!({"system":"OLD SPINE"}), None, None, None, 0).unwrap();
    pre.shutdown().await;
    // switch config to p/m while session still points at removed provider
    let mut cfg = provider_config(); cfg["provider"] = json!("p"); cfg["model"] = json!("m");
    fs::write(home.path().join("config.json"), serde_json::to_string(&cfg).unwrap()).unwrap();
    let host = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), ..Default::default() }).await.unwrap();
    let rt = host.resume_session(Some(&stale.id), false).await.unwrap();
    let r = rt.lock().await;
    assert_eq!(r.selection.as_ref().unwrap().provider, "p");
    assert_eq!(r.selection.as_ref().unwrap().model, "m");
    assert_eq!(r.meta.provider, "p"); assert_eq!(r.meta.model, "m");
    assert!(r.client.is_some());
    drop(r);
    let loaded = host.store.load(&stale.id).unwrap();
    assert_eq!(loaded.meta.provider, "p"); assert_eq!(loaded.meta.model, "m");
    host.shutdown().await;
}

#[tokio::test]
async fn route_capabilities_flag_gateway_degradation_and_doctor_surfaces_it() {
    // Third-party anthropic-compatible gateway serving a DeepSeek model: beta-only features degrade.
    let gw = json!({"provider":"go","model":"deepseek-v4.1-flash","providers":{"go":{"kind":"anthropic-compatible","label":"Go","baseUrl":"https://opencode.ai/inference/go","models":["deepseek-v4.1-flash"],"enabled":true}}});
    let (host, _home, _cwd) = setup_host(Some(gw), &[], true, HostOptions { api_key: Some("sk-test-key".into()), ..Default::default() }).await;
    let sel = host.selection().unwrap();
    let client = host.client();
    let caps = route_capabilities(&host.config(), &sel, client.as_ref());
    assert_eq!(caps["betaFeatures"], false);
    assert_eq!(caps["thinkingToggle"], true);
    assert_eq!(caps["reasoningReplay"], true);
    assert_eq!(caps["prefixContinuation"], "user-turn");
    assert_eq!(caps["strictTools"], false);
    let degraded: Vec<String> = caps["degraded"].as_array().unwrap().iter().filter_map(|v| v.as_str().map(String::from)).collect();
    assert_eq!(degraded.len(), 1, "{degraded:?}");
    assert!(degraded[0].contains("prefix continuation falls back to a user"));
    let report = hardeep::commands::build_doctor_report(&host, false).await;
    let cap = report["checks"].as_array().unwrap().iter().find(|c| c["id"] == "capabilities").expect("doctor capabilities check");
    assert_eq!(cap["status"], "warn");
    assert!(cap["detail"].as_str().unwrap().contains("prefix continuation via user turn"));
    assert!(cap["detail"].as_str().unwrap().contains("prefix continuation falls back"));
    host.shutdown().await;

    // First-party DeepSeek route: no degradation, doctor reports full capabilities.
    let official = json!({"provider":"deepseek","model":"deepseek-v4.1-flash","providers":{"deepseek":{"kind":"deepseek","label":"DeepSeek","baseUrl":"https://api.deepseek.com","models":["deepseek-v4.1-flash"],"enabled":true}}});
    let (host2, _home2, _cwd2) = setup_host(Some(official), &[], true, HostOptions { api_key: Some("sk-test-key".into()), ..Default::default() }).await;
    let sel2 = host2.selection().unwrap();
    let client2 = host2.client();
    let caps2 = route_capabilities(&host2.config(), &sel2, client2.as_ref());
    assert_eq!(caps2["betaFeatures"], true);
    assert_eq!(caps2["prefixContinuation"], "native");
    assert_eq!(caps2["degraded"].as_array().unwrap().len(), 0);
    let report2 = hardeep::commands::build_doctor_report(&host2, false).await;
    let cap2 = report2["checks"].as_array().unwrap().iter().find(|c| c["id"] == "capabilities").unwrap();
    assert_eq!(cap2["status"], "ok");
    host2.shutdown().await;

    // Configured strictTools on a gateway is reported as a non-beta endpoint risk.
    let strict_gw = json!({"provider":"go","model":"deepseek-v4.1-flash","providers":{"go":{"kind":"anthropic-compatible","label":"Go","baseUrl":"https://opencode.ai/inference/go","models":["deepseek-v4.1-flash"],"enabled":true,"strictTools":true}}});
    let (host3, _home3, _cwd3) = setup_host(Some(strict_gw), &[], true, HostOptions { api_key: Some("sk-test-key".into()), ..Default::default() }).await;
    let sel3 = host3.selection().unwrap();
    let client3 = host3.client();
    let caps3 = route_capabilities(&host3.config(), &sel3, client3.as_ref());
    assert_eq!(caps3["strictTools"], true);
    let degraded3: Vec<String> = caps3["degraded"].as_array().unwrap().iter().filter_map(|v| v.as_str().map(String::from)).collect();
    assert!(degraded3.iter().any(|d| d.contains("non-beta endpoint")), "{degraded3:?}");
    host3.shutdown().await;
}

#[tokio::test]
async fn rewind_apply_prunes_removed_turn_usage_and_stats() {
    let (host, _home, _cwd) = setup_host(Some(provider_config()), &[], true, HostOptions::default()).await;
    let rt = host.new_session(None).await.unwrap();
    let mut r = rt.lock().await;
    host.store.append_message(&mut r.session, Message::user("first"), Some("t1")).unwrap();
    host.store.append_message(&mut r.session, Message::new("assistant", json!("one")), Some("t1")).unwrap();
    host.store.append_message(&mut r.session, Message::user("second"), Some("t2")).unwrap();
    host.store.append_message(&mut r.session, Message::new("assistant", json!("two")), Some("t2")).unwrap();
    r.session.meta.extra.insert("totals".into(), json!({"inputTokens":300,"outputTokens":60,"cachedTokens":120,"cacheMissTokens":180,"requests":4,"turns":2,"costUsd":0.03,"cacheSavedUsd":0.01}));
    r.session.meta.extra.insert("turnStats".into(), json!({
        "t1":{"inputTokens":100,"outputTokens":20,"cachedTokens":40,"cacheMissTokens":60,"requests":2,"costUsd":0.01,"cacheSavedUsd":0.004},
        "t2":{"inputTokens":200,"outputTokens":40,"cachedTokens":80,"cacheMissTokens":120,"requests":2,"costUsd":0.02,"cacheSavedUsd":0.006}
    }));
    r.session.meta.extra.insert("assistantStats".into(), json!([{"turnId":"t1"},{"turnId":"t2"}]));
    r.session.meta.extra.insert("lastRequestUsage".into(), json!({"turnId":"t2"}));
    r.session.meta.extra.insert("lastUsage".into(), json!({"inputTokens":200}));
    host.store.save_meta(&mut r.session).unwrap();
    let payload = host.rewind_apply(&mut r, 1).unwrap();
    assert_eq!(payload["turnsRemaining"], 1);
    assert_eq!(r.session.events.len(), 2);
    let totals = &r.session.meta.extra["totals"];
    assert_eq!(totals["inputTokens"], 100); assert_eq!(totals["outputTokens"], 20); assert_eq!(totals["cachedTokens"], 40); assert_eq!(totals["cacheMissTokens"], 60); assert_eq!(totals["requests"], 2); assert_eq!(totals["turns"], 1);
    assert!((totals["costUsd"].as_f64().unwrap() - 0.01).abs() < 1e-9);
    assert!(r.session.meta.extra["turnStats"].get("t2").is_none());
    assert_eq!(r.session.meta.extra["assistantStats"].as_array().unwrap().len(), 1);
    assert_eq!(r.session.meta.extra["lastRequestUsage"], Value::Null);
    assert_eq!(r.session.meta.extra["lastUsage"], Value::Null);
    // persisted to disk as well
    let saved = host.store.load(&r.session.id).unwrap();
    assert_eq!(saved.meta.extra["totals"]["inputTokens"], 100);
    assert_eq!(saved.meta.extra["lastRequestUsage"], Value::Null);
    drop(r);
    host.shutdown().await;
}
