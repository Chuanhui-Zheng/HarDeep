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
