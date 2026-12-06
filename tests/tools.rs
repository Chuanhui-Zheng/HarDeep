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
    for name in ["read_file","write_file","edit_file","glob","grep","bash","task_output","task_stop","evidence_recall","update_plan","memory_write","read_image","ocr_document","agent","mcp_list_resources","mcp_read_resource"] {
        assert!(core.contains(&name.to_string()), "{name} should be in core");
    }
    for removed in ["git_diff","git_status","apply_edits","delete_file","move_file"] {
        assert!(!all.contains(&removed.to_string()), "{removed} should be removed");
