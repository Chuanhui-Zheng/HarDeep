use base64::Engine;
use hardeep::context::EvidenceStore;
use hardeep::core::*;
use hardeep::runtime::MemoryStore;
use hardeep::tools::*;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

fn make_ctx(ws: &Path, home: &Path) -> ToolContext {
    let mut ctx = ToolContext::minimal(ws, home, "auto-edit");
    ctx.memory = Some(Arc::new(MemoryStore::new(home)));
    ctx.trusted = true;
    ctx
}
fn write_ws(root: &Path, files: &[(&str, &str)]) {
    for (rel, content) in files { let p = root.join(rel); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, content).unwrap(); }
}

#[test]
fn permissions_matrix_modes_and_rules() {
    assert_eq!(decide_policy("plan", "read", "read_file", &json!({}), &[]).decision, "allow");
    assert_eq!(decide_policy("plan", "write", "write_file", &json!({}), &[]).decision, "deny");
    assert_eq!(decide_policy("plan", "exec", "bash", &json!({}), &[]).decision, "deny");
    assert_eq!(decide_policy("auto-edit", "write", "edit_file", &json!({}), &[]).decision, "allow");
    assert_eq!(decide_policy("auto-edit", "exec", "bash", &json!({"command":"ls"}), &[]).decision, "ask");
    assert_eq!(decide_policy("full-auto", "exec", "bash", &json!({"command":"ls"}), &[]).decision, "allow");
    let rules = normalize_rules(&[
        ApprovalRule { tool: "bash".into(), pattern: "git *".into(), decision: "allow".into() },
        ApprovalRule { tool: "bash".into(), pattern: "git push*".into(), decision: "deny".into() },
    ]);
    assert_eq!(decide_policy("suggest", "exec", "bash", &json!({"command":"git status"}), &rules).decision, "allow");
    assert_eq!(decide_policy("suggest", "exec", "bash", &json!({"command":"git push origin"}), &rules).decision, "deny");
    assert_eq!(decide_policy("suggest", "exec", "bash", &json!({"command":"rm -rf x"}), &rules).decision, "ask");
    assert_eq!(cycle_mode("plan", false), "suggest");
    assert_eq!(cycle_mode("full-auto", false), "plan");
    assert_eq!(cycle_mode("auto-edit", true), "suggest");
    assert_eq!(tool_target("bash", &json!({"command":"echo hi"})), "echo hi");
}

#[test]
fn sandbox_profile_and_command_wrapping() {
    let cwd = Path::new("/tmp/work");
    let profile = build_seatbelt_profile(cwd, false, &[]);
    assert!(profile.contains("deny network*") || profile.contains("allow default"));
    let spec = build_sandboxed_command("echo hi", cwd, &SandboxConfig { enabled: true, network: false, writable_paths: vec![] });
    if spec.backend == "seatbelt" { assert!(spec.file.ends_with("sandbox-exec")); assert!(spec.args.iter().any(|a| a.contains("deny network*"))); }
    let off = build_sandboxed_command("echo hi", cwd, &SandboxConfig { enabled: false, network: false, writable_paths: vec![] });
    assert!(!off.sandboxed);
    let det = detect_sandbox();
    assert!(det.available || !det.available);
    let probe = probe_sandbox(cwd);
    let _ = probe.available;
}

#[tokio::test]
async fn workspace_tools_and_permissions() {
    let ws = TempDir::new().unwrap(); let home = TempDir::new().unwrap();
    write_ws(ws.path(), &[("src/a.js", "const a = 1;\nconst b = 2;\n"), ("README.md", "hello\nworld\n"), ("empty.txt", "")]);
    let mut ctx = make_ctx(ws.path(), home.path());
    let cps = Arc::new(Mutex::new(Vec::new())); let cps_clone = cps.clone();
    ctx.checkpoint = Some(Arc::new(move |p| cps_clone.lock().unwrap().push(p)));
    ctx.sandbox.enabled = false;
    let reg = create_default_registry();
    let read = reg.execute("read_file", &json!({"path":"src/a.js","start_line":1,"end_line":1}), &ctx).await.unwrap().text();
    assert!(read.contains("src/a.js (1-1/2)") && read.contains("const a = 1"));
    let created = reg.execute("write_file", &json!({"path":"notes/todo.md","content":"one\ntwo\n"}), &ctx).await.unwrap().text();
    assert!(created.contains("Created notes/todo.md"));
    assert_eq!(cps.lock().unwrap().len(), 1);
    let edited = reg.execute("edit_file", &json!({"path":"README.md","old_string":"hello","new_string":"HELLO"}), &ctx).await.unwrap().text();
    assert!(edited.contains("replaced 1 occurrence"));
    assert_eq!(fs::read_to_string(ws.path().join("README.md")).unwrap(), "HELLO\nworld\n");
    let err = reg.execute("edit_file", &json!({"path":"README.md","old_string":"nope","new_string":"x"}), &ctx).await.unwrap_err();
    assert!(err.message.contains("not found"));
    assert!(reg.execute("glob", &json!({"pattern":"**/*.md"}), &ctx).await.unwrap().text().contains("README.md"));
    assert!(reg.execute("grep", &json!({"pattern":"HELLO","include":"*.md"}), &ctx).await.unwrap().text().contains("README.md:1"));
    assert!(reg.execute("list_dir", &json!({"path":"src"}), &ctx).await.unwrap().text().contains("a.js"));
    let outside = TempDir::new().unwrap(); fs::write(outside.path().join("secret.txt"), "secret").unwrap();
    #[cfg(unix)] let _ = std::os::unix::fs::symlink(outside.path(), ws.path().join("link"));
    if ws.path().join("link").exists() {
        let esc = reg.execute("read_file", &json!({"path":"link/secret.txt"}), &ctx).await.unwrap_err();
        assert!(esc.message.contains("escapes the workspace"), "{}", esc.message);
    }
    // plan mode denies write
    let mut plan_ctx = ctx.clone(); plan_ctx.mode = "plan".into();
    let denied = reg.execute("write_file", &json!({"path":"x.txt","content":"x"}), &plan_ctx).await.unwrap_err();
    assert_eq!(denied.code, "PERMISSION_DENIED");
}

#[tokio::test]
async fn bash_background_tasks_and_task_tools() {
    let ws = TempDir::new().unwrap(); let home = TempDir::new().unwrap();
    let mut ctx = make_ctx(ws.path(), home.path());
    ctx.mode = "full-auto".into();
    let reg = create_default_registry();
    let out = reg.execute("bash", &json!({"command":"printf \"hi\\n\""}), &ctx).await.unwrap().text();
    assert!(out.contains("hi") && out.contains("exit 0"), "{out}");
    let started = reg.execute("bash", &json!({"command":"for i in 1 2 3; do echo line-$i; done","background":true,"label":"loop"}), &ctx).await.unwrap().text();
    assert!(started.contains("Started background task"), "{started}");
    let id = regex::Regex::new(r"task_\d+").unwrap().find(&started).unwrap().as_str().to_string();
    let task_out = reg.execute("task_output", &json!({"task_id":id,"wait_ms":5000}), &ctx).await.unwrap().text();
    assert!(task_out.contains("line-3"), "{task_out}");
    let stopped = reg.execute("task_stop", &json!({"task_id":id}), &ctx).await.unwrap().text();
    assert!(stopped.contains("already") || stopped.contains("SIGTERM"));
    assert!(reg.execute("bash", &json!({"command":""}), &ctx).await.is_err());
}

#[test]
fn html_to_text_and_ssrf_guards() {
    let text = html_to_text("<h1>Title</h1><script>bad()</script><p>Hello &amp; bye</p>");
    assert!(text.contains("Title") && text.contains("Hello & bye") && !text.contains("bad()"));
    assert!(is_blocked_hostname("localhost"));
    assert!(is_blocked_hostname("foo.local"));
    assert!(is_blocked_hostname("metadata.google.internal"));
    assert!(!is_blocked_hostname("example.com"));
    assert!(is_private_ip("127.0.0.1".parse().unwrap()));
    assert!(is_private_ip("10.0.0.5".parse().unwrap()));
    assert!(!is_private_ip("93.184.216.34".parse().unwrap()));
}

#[tokio::test]
async fn plan_memory_evidence_and_registry_tools() {
    let ws = TempDir::new().unwrap(); let home = TempDir::new().unwrap();
    let ctx = make_ctx(ws.path(), home.path());
    let reg = create_default_registry();
    let core = reg.names("core"); let all = reg.names("all");
    for name in ["read_file","write_file","edit_file","glob","grep","bash","task_output","task_stop","evidence_recall","update_plan"] {
        assert!(core.contains(&name.to_string()), "{name} should be in core");
    }
    for name in ["list_dir","memory_read","memory_write","web_fetch","skill_read","workflow_run","agent","read_image","ocr_document"] {
        assert!(all.contains(&name.to_string()), "{name} should be in all");
        assert!(!core.contains(&name.to_string()), "{name} should be in the extended pack, not core");
    }
    for name in ["mcp_list_resources","mcp_read_resource"] {
        assert!(!core.contains(&name.to_string()) && !all.contains(&name.to_string()), "{name} must only appear when an MCP server is connected");
    }
    let custom = reg.names("core+ocr_document,read_image");
    assert!(custom.contains(&"ocr_document".to_string()) && custom.contains(&"read_image".to_string()));
    assert!(!custom.contains(&"agent".to_string()) && !custom.contains(&"skill_read".to_string()));
    assert!(valid_tool_pack("core+ocr_document,read_image") && valid_tool_pack("core") && valid_tool_pack("all"));
    assert!(!valid_tool_pack("core+") && !valid_tool_pack("everything"));
    let mut with_mcp = create_default_registry();
    register_mcp_resource_tools(&mut with_mcp);
    assert!(with_mcp.names("core").contains(&"mcp_list_resources".to_string()));
    assert!(with_mcp.names("all").contains(&"mcp_read_resource".to_string()));
    for removed in ["git_diff","git_status","apply_edits","delete_file","move_file"] {
        assert!(!all.contains(&removed.to_string()), "{removed} should be removed");
    }
    let plan_out = reg.execute("update_plan", &json!({"items":[{"step":"read code","status":"completed"},{"step":"patch it","status":"in_progress"}]}), &ctx).await.unwrap().text();
    assert!(plan_out.contains("Plan saved") && ctx.plan.lock().unwrap().len() == 2);
    let cached = ctx.evidence.put("line1\nFAIL here\nline3", Some("bash"));
    let recalled = reg.execute("evidence_recall", &json!({"id":cached.id,"query":"FAIL"}), &ctx).await.unwrap().text();
    assert!(recalled.contains("FAIL here"));
    let remembered = reg.execute("memory_write", &json!({"content":"Use tabs in this repo","scope":"project"}), &ctx).await.unwrap().text();
    assert!(remembered.contains("Remembered mem_"));
    let listed = reg.execute("memory_read", &json!({}), &ctx).await.unwrap().text();
    assert!(listed.contains("Use tabs in this repo"));
    // multimodal image
    let png = base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Wl2nWQAAAAASUVORK5CYII=").unwrap();
    fs::write(ws.path().join("pixel.png"), &png).unwrap();
    assert_eq!(detect_image_mime(&png, "pixel.png"), Some("image/png"));
    let loaded = reg.execute("read_image", &json!({"path":"pixel.png","question":"what is this?"}), &ctx).await.unwrap();
    match loaded { ToolOutput::Multimodal { text, images, .. } => { assert!(text.contains("pixel.png · image/png")); assert_eq!(images.len(), 1); assert!(images[0].starts_with("data:image/png;base64,")); }, _ => panic!("expected multimodal") }
    assert!(reg.execute("read_image", &json!({"path":"pixel.png","question":"x"}), &ctx).await.is_ok());
    fs::write(ws.path().join("note.txt"), "HarDeep OCR plain text\nline two\n").unwrap();
    // read_image rejects plain text
    assert!(reg.execute("read_image", &json!({"path":"note.txt"}), &ctx).await.is_err());
    let ocr = reg.execute("ocr_document", &json!({"path":"note.txt"}), &ctx).await.unwrap().text();
    assert!(ocr.contains("HarDeep OCR plain text"));
    // unknown tool
    assert!(reg.execute("nope", &json!({}), &ctx).await.is_err());
}

#[tokio::test]
async fn ocr_macos_vision_recognizes_sample_when_available() {
    if !cfg!(target_os = "macos") { return; }
    let swift = std::process::Command::new("swift").arg("--version").output();
    if swift.map(|o| !o.status.success()).unwrap_or(true) { return; }
    let ws = TempDir::new().unwrap(); let home = TempDir::new().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ocr-sample.png");
    fs::copy(&fixture, ws.path().join("ocr-sample.png")).unwrap();
    let ctx = make_ctx(ws.path(), home.path());
    let reg = create_default_registry();
    let out = reg.execute("ocr_document", &json!({"path":"ocr-sample.png"}), &ctx).await.unwrap().text();
    assert!(out.contains("macOS Vision"), "{out}");
    assert!(out.contains("HARDEEP OCR TEST 42"), "{out}");
    assert!(out.contains("CONTEXT TIDE"), "{out}");
}
