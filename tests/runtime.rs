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
            if q.is_empty() { ApprovalDecision::Deny } else { q.remove(0) }
        })
    }));
    let request = ApprovalRequest { tool: "bash".into(), args: json!({"command":"ls"}), risk: "exec".into(), reason: "approval".into(), target: "ls".into(), session_id: "ses_1".into() };
    let (d, cached) = broker.approve(request.clone()).await;
    assert_eq!(d, ApprovalDecision::AllowOnce); assert!(!cached);
    let (d, cached) = broker.approve(request.clone()).await;
    assert_eq!(d, ApprovalDecision::AllowOnce); assert!(!cached);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let exact_req = ApprovalRequest { tool: "edit_file".into(), args: json!({"path":"a.txt","old_string":"a","new_string":"b"}), risk: "write".into(), reason: "r".into(), target: "a.txt".into(), session_id: "ses_2".into() };
    let (d, _) = broker.approve(exact_req.clone()).await;
    assert_eq!(d, ApprovalDecision::AllowExact);
    let (d, cached) = broker.approve(exact_req.clone()).await;
    assert_eq!(d, ApprovalDecision::AllowExact); assert!(cached);
    assert!(broker.is_granted("ses_2", "edit_file", &exact_req.args).is_some());
    assert!(broker.is_granted("ses_2", "edit_file", &json!({"path":"a.txt","old_string":"c","new_string":"d"})).is_none());
    let bash_req = ApprovalRequest { tool: "bash".into(), args: json!({"command":"ls"}), risk: "exec".into(), reason: "r".into(), target: "ls".into(), session_id: "ses_2".into() };
    let (d, _) = broker.approve(bash_req.clone()).await;
    assert_eq!(d, ApprovalDecision::AllowSession);
    assert_eq!(broker.is_granted("ses_2", "bash", &json!({"command":"anything"})).as_deref(), Some("session"));
    assert_eq!(broker.is_granted("ses_2", "edit_file", &exact_req.args).as_deref(), Some("exact"));
    broker.clear_session("ses_2");
    assert!(broker.is_granted("ses_2", "edit_file", &exact_req.args).is_none());
    assert!(broker.is_granted("ses_2", "bash", &json!({"command":"x"})).is_none());
    assert_eq!(ApprovalBroker::normalize_decision_str("allow_once"), ApprovalDecision::AllowOnce);
    assert!(!ApprovalBroker::normalize_decision_str("deny").allowed());
}

#[test]
fn memory_goals_skills_and_workflows() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let memory = MemoryStore::new(home.path());
    let e1 = memory.add("Use tabs in this project", "project", &["style".into()], Some(cwd.path()), home.path()).unwrap();
    assert!(e1.id.starts_with("mem_"));
    let e2 = memory.add("User prefers concise answers", "user", &[], Some(cwd.path()), home.path()).unwrap();
    let e3 = memory.add("Run npm test before finishing", "project", &[], Some(cwd.path()), home.path()).unwrap();
    assert!(cwd.path().join(".hardeep/memory.jsonl").exists());
    assert!(home.path().join("memory.jsonl").exists());
    let all = memory.list(Some(cwd.path()), home.path(), "", true).unwrap(); assert_eq!(all.len(), 3);
    let filtered = memory.list(Some(cwd.path()), home.path(), "npm test", true).unwrap(); assert_eq!(filtered[0].id, e3.id);
    assert_eq!(memory.list(Some(cwd.path()), home.path(), "tabs style", true).unwrap().len(), 1);
    let untrusted = memory.list(Some(cwd.path()), home.path(), "", false).unwrap(); assert_eq!(untrusted[0].id, e2.id);
    assert!(memory.add("x", "project", &[], None, home.path()).is_err());
    let snap = memory.format_for_system(Some(cwd.path()), home.path(), 200, true).unwrap();
    assert!(snap.len() <= 205 && snap.contains("Use tabs"));
    let removed = memory.remove(&e1.id, Some(cwd.path()), home.path()).unwrap().unwrap();
    assert_eq!(removed.content, "Use tabs in this project");
    assert!(memory.remove("mem_nope", Some(cwd.path()), home.path()).unwrap().is_none());
    assert_eq!(memory.list(Some(cwd.path()), home.path(), "", true).unwrap().len(), 2);

    let goals = GoalStore::new(home.path());
    assert!(goals.get("ses_a").unwrap().is_none());
    let g1 = goals.set("ses_a", "Ship the context engine", 5000, None).unwrap();
    assert_eq!(g1.status, "active"); assert_eq!(g1.turns, 0);
    assert!(goals.auto_continue("ses_a", 3).unwrap().is_some());
    goals.record_turn("ses_a", 1200).unwrap(); goals.record_turn("ses_a", 1300).unwrap();
    let cur = goals.get("ses_a").unwrap().unwrap(); assert_eq!(cur.turns, 2); assert_eq!(cur.tokens_used, 2500);
    assert_eq!(goals.auto_continue("ses_a", 3).unwrap().unwrap().turns, 2);
    goals.record_turn("ses_a", 2000).unwrap();
    assert!(goals.auto_continue("ses_a", 3).unwrap().is_none());
    goals.set_status("ses_a", "active", None, None, Some(20_000), Some(Some(4))).unwrap();
    assert_eq!(goals.auto_continue("ses_a", 12).unwrap().unwrap().turns, 3);
    goals.record_turn("ses_a", 1).unwrap();
    assert!(goals.auto_continue("ses_a", 12).unwrap().is_none());
    goals.set_status("ses_a", "paused", None, None, None, None).unwrap();
    assert!(goals.auto_continue("ses_a", 12).unwrap().is_none());
    goals.set_status("ses_a", "active", None, None, None, None).unwrap();
    goals.set_status("ses_a", "completed", Some("done"), None, None, None).unwrap();
    assert_eq!(goals.get("ses_a").unwrap().unwrap().note.as_deref(), Some("done"));
    let g2 = goals.set("ses_a", "Next objective", 0, None).unwrap();
    assert_eq!(goals.get("ses_a").unwrap().unwrap().id, g2.id);
    let list = goals.list(Some("ses_a")).unwrap(); assert_eq!(list.len(), 2); assert_eq!(list[0].status, "completed");
    goals.set("ses_b", "Other work", 0, None).unwrap(); goals.set_status("ses_b", "paused", None, None, None, None).unwrap(); goals.set("ses_b", "New work", 0, None).unwrap();
    assert_eq!(goals.list(Some("ses_b")).unwrap()[0].status, "superseded");
    assert_eq!(goals.extract_marker("All done.\nGOAL_COMPLETE").unwrap().0, "completed");
    assert_eq!(goals.extract_marker("GOAL_BLOCKED: no API key").unwrap().1.as_deref(), Some("no API key"));
    assert!(goals.extract_marker("Still working. GOAL_COMPLETE is inline").is_none());
    let prompt = goals.auto_continue_prompt(&g2);
    assert!(prompt.contains("goal continuation 1") && prompt.contains("GOAL_COMPLETE"));
    assert!(goals.set_status("ses_missing", "completed", None, None, None, None).is_err());
    assert!(goals.set("ses_a", "   ", 0, None).is_err());
    let fresh = GoalStore::new(home.path()); assert_eq!(fresh.get("ses_b").unwrap().unwrap().objective, "New work");

    // skills
    fs::create_dir_all(home.path().join("skills/triage")).unwrap();
    fs::write(home.path().join("skills/triage/SKILL.md"), "---\nname: triage\ndescription: Triage failing tests\n---\n# Triage\n1. Reproduce\n").unwrap();
    fs::write(home.path().join("skills/quick.md"), "Quick note\nSecond line\n").unwrap();
    fs::create_dir_all(cwd.path().join(".hardeep/skills")).unwrap();
    fs::write(cwd.path().join(".hardeep/skills/project-rule.md"), "# Project rule\nNever touch generated files.\n").unwrap();
    fs::write(cwd.path().join(".hardeep/skills/triage.md"), "---\ndescription: Project triage override\n---\nProject triage steps.\n").unwrap();
    let untrusted = SkillStore::new(home.path(), cwd.path(), false, vec![]);
    let mut names: Vec<String> = untrusted.list().iter().map(|s| s.name.clone()).collect(); names.sort();
    assert_eq!(names, vec!["quick", "triage"]);
    let triage = untrusted.get("triage").unwrap(); assert_eq!(triage.description, "Triage failing tests"); assert!(!triage.content.contains("frontmatter"));
    assert!(untrusted.get("project-rule").is_none());
    let trusted = SkillStore::new(home.path(), cwd.path(), true, vec![]);
    let mut names: Vec<String> = trusted.list().iter().map(|s| s.name.clone()).collect(); names.sort();
    assert_eq!(names, vec!["project-rule", "quick", "triage"]);
    let over = trusted.get("triage").unwrap(); assert_eq!(over.description, "Project triage override"); assert_eq!(over.source, "project"); assert!(over.content.contains("Project triage steps"));
    assert!(trusted.get("../evil").is_none());

    // workflows
    assert!(validate_workflow(&json!({"name":"bad name","steps":[]}), "x").is_err());
    assert!(validate_workflow(&json!({"name":"ok","steps":[]}), "x").is_err());
    assert!(validate_workflow(&json!({"name":"ok","steps":[{"id":"a","prompt":"x"},{"id":"a","prompt":"y"}]}), "x").is_err());
    assert!(validate_workflow(&json!({"name":"ok","steps":[{"id":"a","prompt":"x","role":"admin"}]}), "x").is_err());
    let def = validate_workflow(&json!({"name":"custom","description":"d","steps":[{"id":"first","prompt":"Do {{task}}","mode":"suggest"},{"id":"second","role":"general","mode":"full-auto","prompt":"Prev: {{prev}} / {{steps.first}}"}]}), "x").unwrap();
    assert_eq!(def.steps.len(), 2);
    write_json(&home.path().join("workflows/custom.json"), &json!({"name":"custom","description":"Custom flow","steps":[{"id":"first","prompt":"Do {{task}}","mode":"suggest"},{"id":"second","mode":"full-auto","prompt":"Prev: {{prev}} / {{steps.first}}"}]}));
    write_json(&home.path().join("workflows/broken.json"), &json!({"name":"broken","steps":[]}));
    write_json(&cwd.path().join(".hardeep/workflows/projectflow.json"), &json!({"name":"projectflow","description":"Project only","steps":[{"id":"only","prompt":"Project {{task}}"}]}));
    let mut wm = WorkflowManager::new(home.path(), cwd.path(), true);
    let list = wm.list();
    assert!(list.iter().any(|w| w.name == "review" && w.source == "builtin"));
    assert!(list.iter().any(|w| w.name == "custom" && w.source == "user"));
    assert!(list.iter().any(|w| w.name == "projectflow" && w.source == "project"));
    assert!(wm.warnings.iter().any(|w| w.contains("broken.json")));
    let mut untrusted_wf = WorkflowManager::new(home.path(), cwd.path(), false);
    assert!(untrusted_wf.get("projectflow").is_none());
    assert!(wm.get("missing").is_none());
    let mut steps = std::collections::BTreeMap::new(); steps.insert("a".to_string(), "A".to_string());
    assert_eq!(wm.render("{{task}} {{steps.a}} {{prev}} {{unknown}}", "T", "P", &steps), "T A P ");
    assert_eq!(WorkflowManager::effective_mode(&WorkflowStep { id: "x".into(), role: "explorer".into(), mode: Some("full-auto".into()), prompt: "p".into() }, "full-auto"), "plan");
    assert_eq!(WorkflowManager::effective_mode(&WorkflowStep { id: "x".into(), role: "general".into(), mode: Some("full-auto".into()), prompt: "p".into() }, "auto-edit"), "auto-edit");
    assert_eq!(WorkflowManager::effective_mode(&WorkflowStep { id: "x".into(), role: "general".into(), mode: Some("suggest".into()), prompt: "p".into() }, "auto-edit"), "suggest");
    assert_eq!(WorkflowManager::effective_mode(&WorkflowStep { id: "x".into(), role: "general".into(), mode: None, prompt: "p".into() }, "plan"), "plan");
}

#[test]
fn extension_sources_packages_prompts_themes() {
    let npm = normalize_package_source("npm:@scope/pack@1.2.3").unwrap(); assert_eq!((npm.kind.as_str(), npm.spec.as_str()), ("npm", "@scope/pack@1.2.3"));
    let git = normalize_package_source("git:github.com/user/repo@v1").unwrap(); assert_eq!(git.kind, "git"); assert!(git.spec.starts_with("git+https://github.com/user/repo") && git.spec.ends_with("#v1"), "{}", git.spec);
    let https = normalize_package_source("https://github.com/user/repo").unwrap(); assert!(https.spec.starts_with("git+https://github.com/user/repo.git"), "{}", https.spec);
    assert_eq!(normalize_package_source("./local-path").unwrap().kind, "local");
    assert_eq!(normalize_package_source("plain-package").unwrap().kind, "npm");
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let pkg = home.path().join("local-pack"); fs::create_dir_all(pkg.join("prompts")).unwrap();
    write_json(&pkg.join("package.json"), &json!({"name":"local-pack","version":"0.1.0","keywords":["pi-package"],"pi":{"prompts":["./prompts/*.md"]}}));
    fs::write(pkg.join("prompts/review.md"), "---\ndescription: Local review\nargument-hint: <file>\n---\nReview $1 carefully. Extra: $ARGUMENTS").unwrap();
    let record = install_package(home.path(), pkg.to_str().unwrap(), cwd.path()).unwrap();
    assert_eq!(record.kind, "local"); assert_eq!(record.name, "local-pack");
    let mut cfg = base_config();
    cfg["extensions"] = json!({"enabled":true,"dirs":[],"packages":[serde_json::to_value(&record).unwrap()]});
    let norm = normalize_config(&cfg);
    let mut em = ExtensionManager::new(home.path(), cwd.path(), true); em.load(&norm);
    assert!(em.prompts.contains_key("review"));
    assert_eq!(em.render_prompt("review", "src/a.js urgent").unwrap(), "Review src/a.js carefully. Extra: src/a.js urgent");
    assert_eq!(render_prompt_template("A $1 B $2 C $ARGUMENTS", "one two three"), "A one B two C one two three");
    assert_eq!(render_prompt_template("literal", ""), "literal");
    // themes/skills via package + user dirs
    fs::create_dir_all(home.path().join("themes")).unwrap(); fs::write(home.path().join("themes/paper.json"), json!({"name":"paper","bg":"#faf7f0","accent":"#0f8b8d"}).to_string()).unwrap();
    fs::create_dir_all(home.path().join("skills/hello")).unwrap(); fs::write(home.path().join("skills/hello/SKILL.md"), "---\ndescription: Says hi\n---\nSay hi.").unwrap();
    em.load(&norm);
    assert!(em.theme_names.contains(&"paper".to_string()));
    let extra = em.extra_themes.get("paper").unwrap(); assert_eq!(extra.get("bg").map(String::as_str), Some("#faf7f0")); assert_eq!(extra.get("accent").map(String::as_str), Some("#0f8b8d"));
    uninstall_package(home.path(), &serde_json::to_value(&record).unwrap()).unwrap();
}

fn fixture_bin() -> String { env!("CARGO_BIN_EXE_hardeep").to_string() }

#[tokio::test]
async fn mcp_stdio_fixture_tools_resources_and_errors() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let mut cfg = base_config();
    cfg["mcp"] = json!({"servers": {"fixture": {"command": fixture_bin(), "args": ["__mcp-fixture"]}}});
    write_json(&home.path().join("config.json"), &cfg);
    write_json(&home.path().join("auth.json"), &json!({"providers":{"test":{"apiKey":"sk-test"}}}));
    let host = Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(true), ..Default::default() }).await.unwrap();
    let status = host.mcp().status();
    assert_eq!(status.len(), 1);
    assert_eq!(status[0]["name"], "fixture"); assert_eq!(status[0]["state"], "ready", "{}", status[0]);
    assert_eq!(status[0]["serverInfo"]["name"], "fixture-mcp");
    assert_eq!(status[0]["tools"].as_array().unwrap().len(), 2);
    assert_eq!(status[0]["tools"][0]["registeredAs"], "mcp__fixture__echo");
    assert_eq!(status[0]["resources"][0]["uri"], "fixture://readme");
    assert_eq!(status[0]["resourceTemplates"][0]["uriTemplate"], "fixture://items/{id}");
    assert_eq!(status[0]["prompts"][0]["name"], "hello");
    let reg = host.registry();
    assert!(reg.names("core").contains(&"mcp__fixture__echo".to_string()));
    let mut ctx = ToolContext::minimal(cwd.path(), home.path(), "plan"); ctx.mcp = Some(host.mcp()); ctx.sandbox.enabled = false;
    assert_eq!(reg.execute("mcp__fixture__echo", &json!({"text":"hello"}), &ctx).await.unwrap().text(), "echo:hello");
    let denied = reg.execute("mcp__fixture__shout", &json!({"text":"x"}), &ctx).await.unwrap_err();
    assert_eq!(denied.code, "PERMISSION_DENIED");
    ctx.mode = "full-auto".into();
    assert_eq!(reg.execute("mcp__fixture__shout", &json!({"text":"quiet"}), &ctx).await.unwrap().text(), "QUIET");
    let list = reg.execute("mcp_list_resources", &json!({}), &ctx).await.unwrap().text();
    assert!(list.contains("fixture://readme"));
    let read = reg.execute("mcp_read_resource", &json!({"uri":"fixture://readme"}), &ctx).await.unwrap().text();
    assert!(read.contains("Fixture resource body"));
    let missing = host.mcp().read_resource("fixture://missing", None).await.unwrap_err();
    assert!(missing.message.contains("not found") || missing.message.contains("Unknown resource"));
    host.shutdown().await;
    // broken server records error instead of crashing host
    let mut servers = std::collections::BTreeMap::new();
    servers.insert("broken".to_string(), json!({"command":"/nonexistent/hardeep-mcp-binary","args":[]}));
    let mgr = McpManager::start(&servers, cwd.path()).await;
    let st = mgr.status();
    assert_eq!(st[0]["state"], "error");
    assert!(st[0]["error"].as_str().unwrap_or("").to_lowercase().contains("spawn") || st[0]["error"].as_str().unwrap_or("").to_lowercase().contains("not found"));
    mgr.stop().await;
}

#[tokio::test]
async fn mcp_streamable_http_transport() {
    hardeep::provider::install_crypto();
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
                            let head = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
                            let mut len = 0usize; for line in head.lines().skip(1) { if let Some((k, v)) = line.split_once(':') { if k.eq_ignore_ascii_case("content-length") { len = v.trim().parse().unwrap_or(0); } } }
                            if raw.len() >= hdr_end + 4 + len { break; }
                        }
                    }, Err(_) => break }
                }
                let Some(hdr_end) = find_bytes(&raw, b"\r\n\r\n") else { return; };
                let head = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
                let mut headers = serde_json::Map::new();
                for line in head.lines().skip(1) { if let Some((k, v)) = line.split_once(':') { headers.insert(k.to_lowercase(), json!(v.trim())); } }
                let msg: Value = serde_json::from_slice(&raw[hdr_end + 4..]).unwrap_or_else(|_| json!({}));
                requests.lock().unwrap().push(json!({"headers": headers, "msg": msg}));
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").cloned().unwrap_or(Value::Null);
                let (status, extra, body) = match method {
                    "initialize" => (200, "mcp-session-id: sess-http-1\r\n", json!({"jsonrpc":"2.0","id":id,"result":{"protocolVersion":"2024-11-05","serverInfo":{"name":"http-fixture"},"capabilities":{"tools":{}}}}).to_string()),
                    "notifications/initialized" => (202, "", String::new()),
                    "tools/list" => (200, "", json!({"jsonrpc":"2.0","id":id,"result":{"tools":[{"name":"ping","description":"Ping","inputSchema":{"type":"object","properties":{}},"annotations":{"readOnlyHint":true}}]}}).to_string()),
                    "tools/call" => (200, "", json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":"pong"}]}}).to_string()),
                    "resources/list" => (200, "", json!({"jsonrpc":"2.0","id":id,"result":{"resources":[]}}).to_string()),
                    "resources/templates/list" => (200, "", json!({"jsonrpc":"2.0","id":id,"result":{"resourceTemplates":[]}}).to_string()),
                    "prompts/list" => (200, "", json!({"jsonrpc":"2.0","id":id,"result":{"prompts":[]}}).to_string()),
                    _ => (200, "", json!({"jsonrpc":"2.0","id":id,"result":{}}).to_string()),
                };
                let resp = format!("HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                let _ = stream.write_all(resp.as_bytes()).await; let _ = stream.flush().await;
            });
        }
    });
    let url = format!("http://127.0.0.1:{}/mcp", addr.port());
    let mut servers = std::collections::BTreeMap::new();
    servers.insert("remote".to_string(), json!({"url": url, "headers": {"x-test": "yes"}}));
    let mgr = McpManager::start(&servers, std::env::temp_dir().as_path()).await;
    let status = mgr.status();
    assert_eq!(status[0]["state"], "ready", "{}", status[0]);
    assert_eq!(status[0]["transport"], "http");
    assert_eq!(status[0]["tools"][0]["name"], "ping");
    assert_eq!(mgr.call_tool("remote", "ping", json!({})).await.unwrap().text(), "pong");
    let reqs = requests.lock().unwrap().clone();
    assert_eq!(reqs[0]["msg"]["method"], "initialize");
    assert_eq!(reqs[0]["headers"]["x-test"], "yes");
    assert!(reqs.iter().any(|r| r["headers"]["mcp-session-id"] == "sess-http-1"));
    mgr.stop().await;
}
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> { haystack.windows(needle.len()).position(|w| w == needle) }

#[test]
fn deepseek_stable_system_prefix_is_shared_between_parent_and_subagent() {
    let cwd = std::path::Path::new("/tmp/example-workspace");
    let instructions = "<project_instructions file=\"AGENTS.md\">\nUse tabs.\n</project_instructions>";
    let parent = hardeep::runtime::build_system_prompt(cwd, true, "auto-edit", "all", instructions, "- use tabs", &[], None, "", "");
    let sub = hardeep::runtime::build_system_prompt(cwd, true, "plan", "all", instructions, "- use tabs", &[], Some("explorer"), "", "Parent session ses_abc; parent mode auto-edit.");
    assert!(parent.starts_with("## Operating contract"));
    let stable_parent = hardeep::provider::system_stable_prefix(&parent);
    let stable_sub = hardeep::provider::system_stable_prefix(&sub);
    assert_eq!(stable_parent, stable_sub);
    assert!(stable_parent.contains("## Project instructions"));
    assert!(stable_parent.contains("## Durable memory"));
    assert!(stable_parent.contains("## Web research"));
    assert!(stable_parent.contains("Use web_search for current information") && stable_parent.contains("Use web_fetch for a specific URL"));
    assert!(!stable_parent.contains("## Environment"));
    let parent_role = parent.find("## Role").unwrap();
    assert!(parent[..parent_role].contains("## Environment"));
    assert!(sub.ends_with("Parent session ses_abc; parent mode auto-edit."));
    let tools = vec![json!({"type":"function","function":{"name":"read_file","description":"read","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}}})];
    assert_eq!(hardeep::provider::stable_prefix_hash(&parent, &tools), hardeep::provider::stable_prefix_hash(&sub, &tools));
    assert_ne!(hardeep::provider::prefix_hash(&parent, &tools), hardeep::provider::prefix_hash(&sub, &tools));
}

#[test]
fn fork_at_turn_truncates_and_recomputes_stats_without_touching_original() {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let store = SessionStore::new(home.path());
    let spine = json!({"system":"SPINE","toolPack":"core"});
    let mut s = store.create(cwd.path(), "p", "m", "", "max", "auto-edit", "core", spine, None, None, None, 0).unwrap();
    store.append_message(&mut s, Message::user("turn one"), Some("t1")).unwrap();
    store.append_message(&mut s, Message::new("assistant", json!("answer one")), Some("t1")).unwrap();
    store.append_message(&mut s, Message::user("turn two"), Some("t2")).unwrap();
    store.append_message(&mut s, Message::new("assistant", json!("answer two")), Some("t2")).unwrap();
    store.save_context(&s.id, &ContextState { fold_end: 2, ..Default::default() }).unwrap();
    s.meta.extra.insert("totals".into(), json!({"inputTokens":300,"outputTokens":60,"cachedTokens":120,"cacheMissTokens":180,"requests":4,"turns":2,"costUsd":0.03,"cacheSavedUsd":0.01}));
    s.meta.extra.insert("turnStats".into(), json!({
        "t1": {"inputTokens":100,"outputTokens":20,"cachedTokens":40,"cacheMissTokens":60,"requests":2,"costUsd":0.01,"cacheSavedUsd":0.004},
        "t2": {"inputTokens":200,"outputTokens":40,"cachedTokens":80,"cacheMissTokens":120,"requests":2,"costUsd":0.02,"cacheSavedUsd":0.006}
    }));
    s.meta.extra.insert("assistantStats".into(), json!([
        {"turnId":"t1","inputTokens":100,"outputTokens":20},
        {"turnId":"t2","inputTokens":200,"outputTokens":40}
    ]));
    s.meta.extra.insert("lastRequestUsage".into(), json!({"turnId":"t2","inputTokens":200}));
    s.meta.extra.insert("lastUsage".into(), json!({"inputTokens":200}));
    store.save_meta(&mut s).unwrap();

    let forked = store.fork_at_turn(&s.id, Some(1)).unwrap();
    assert!(forked.meta.title.contains("fork @ turn 1"), "{}", forked.meta.title);
    assert_eq!(forked.meta.forked_from.as_deref(), Some(s.id.as_str()));
    assert_eq!(store.messages(&forked).len(), 2, "only turn one kept");
    assert!(store.load_context(&forked.id).is_none(), "compaction state dropped for partial fork");
    let totals = &forked.meta.extra["totals"];
    assert_eq!(totals["inputTokens"], 100); assert_eq!(totals["outputTokens"], 20); assert_eq!(totals["cachedTokens"], 40); assert_eq!(totals["cacheMissTokens"], 60); assert_eq!(totals["requests"], 2); assert_eq!(totals["turns"], 1);
    assert!((totals["costUsd"].as_f64().unwrap() - 0.01).abs() < 1e-9);
    assert!(forked.meta.extra["turnStats"].get("t2").is_none() && forked.meta.extra["turnStats"].get("t1").is_some());
    assert_eq!(forked.meta.extra["assistantStats"].as_array().unwrap().len(), 1);
    assert_eq!(forked.meta.extra["lastRequestUsage"], Value::Null);
    assert_eq!(forked.meta.extra["lastUsage"], Value::Null);
    // original untouched
    let orig = store.load(&s.id).unwrap();
    assert_eq!(store.messages(&orig).len(), 4);
    assert_eq!(orig.meta.extra["totals"]["inputTokens"], 300);
    assert!(orig.meta.extra["turnStats"].get("t2").is_some());
    // invalid turn is rejected without creating a session
    let err = store.fork_at_turn(&s.id, Some(9)).unwrap_err();
    assert_eq!(err.code, "REWIND_INVALID");
    store.delete(&forked.id).unwrap();
}
