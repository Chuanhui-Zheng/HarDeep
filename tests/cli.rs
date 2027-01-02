use serde_json::{json, Value};
use std::fs;
use std::process::Stdio;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::process::Command;

async fn run_cli(args: &[&str], home: &TempDir, cwd: &TempDir, extra_env: &[(&str, &str)], input: Option<&str>) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hardeep"));
    cmd.args(args).current_dir(cwd.path()).env("HARDEEP_HOME", home.path()).env("HARDEEP_COLOR", "none")
        .env_remove("DEEPSEEK_API_KEY").env_remove("HARDEEP_API_KEY").env_remove("ANTHROPIC_API_KEY").env_remove("GEMINI_API_KEY")
        .env_remove("HARDEEP_UPDATE_CHECK_URL").env_remove("HARDEEP_TEST_API_KEY")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in extra_env { cmd.env(k, v); }
    let mut child = cmd.spawn().unwrap();
    if let Some(i) = input { use tokio::io::AsyncWriteExt; child.stdin.as_mut().unwrap().write_all(i.as_bytes()).await.unwrap(); }
    drop(child.stdin.take());
    let out = tokio::time::timeout(std::time::Duration::from_secs(25), child.wait_with_output()).await.expect("CLI timed out").unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).to_string(), String::from_utf8_lossy(&out.stderr).to_string())
}
fn setup() -> (TempDir, TempDir) { (TempDir::new().unwrap(), TempDir::new().unwrap()) }

#[tokio::test]
async fn cli_version_help_errors_and_non_tty_guidance() {
    let (home, cwd) = setup();
    let (code, out, _) = run_cli(&["--version"], &home, &cwd, &[], None).await; assert_eq!(code, 0); assert_eq!(out.trim(), "hardeep 0.7.6");
    let (_, out, _) = run_cli(&["version"], &home, &cwd, &[], None).await; assert_eq!(out.trim(), "hardeep 0.7.6");
    let (code, out, _) = run_cli(&["--help"], &home, &cwd, &[], None).await; assert_eq!(code, 0);
    assert!(out.contains("HarDeep 0.7.6")); assert!(out.contains("hardeep exec [options]")); assert!(out.contains("hardeep rewind")); assert!(out.contains("hardeep mcp")); assert!(out.contains("hardeep extension"));
    assert!(out.contains("--kind <auto|openai-compatible|anthropic-compatible|deepseek|gemini>")); assert!(out.contains("Website: https://chuanhui-zheng.github.io/HarDeep/"));
    assert!(out.contains("written in Rust"));
    let (code, out, _) = run_cli(&["exec", "--help"], &home, &cwd, &[], None).await; assert_eq!(code, 0);
    assert!(out.contains("Usage: hardeep exec") && out.contains("--verifier") && out.contains("--image"));
    let (_, out, _) = run_cli(&["help", "doctor"], &home, &cwd, &[], None).await; assert!(out.contains("Checks Rust runtime"));
    let (_, out, _) = run_cli(&["help", "mcp"], &home, &cwd, &[], None).await; assert!(out.contains("mcp__<server>__<tool>"));
    let (code, _, err) = run_cli(&["frobnicate"], &home, &cwd, &[], None).await; assert_eq!(code, 2); assert!(err.contains("Unknown command: frobnicate") && err.contains("hardeep --help"));
    let (code, _, err) = run_cli(&["exec", "--nonsense", "hi"], &home, &cwd, &[], None).await; assert_eq!(code, 2); assert!(err.contains("Unknown option: --nonsense"));
    let (code, _, err) = run_cli(&[], &home, &cwd, &[], Some("")).await; assert_eq!(code, 2); assert!(err.contains("NOT_A_TTY") || err.to_lowercase().contains("interactive terminal"));
}

#[tokio::test]
async fn cli_fresh_has_no_provider_and_refuses_honestly() {
    let (home, cwd) = setup();
    let (code, out, err) = run_cli(&["blueprint", "--json"], &home, &cwd, &[], None).await; assert_eq!(code, 0, "{err}");
    let bp: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(bp["tools"]["pack"], "all");
    assert_eq!(bp["provider"]["configured"], false); assert_eq!(bp["provider"]["id"], Value::Null); assert_eq!(bp["models"].as_array().unwrap().len(), 0);
    let core: Vec<&str> = bp["tools"]["core"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for tool in ["read_file", "write_file", "edit_file", "glob", "grep", "bash", "task_output", "task_stop", "evidence_recall", "update_plan"] { assert!(core.contains(&tool), "missing core tool {tool}"); }
    let extended: Vec<&str> = bp["tools"]["extended"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for tool in ["read_image", "ocr_document", "memory_write", "agent", "list_dir", "memory_read", "web_fetch", "web_search", "skill_read", "workflow_run"] { assert!(extended.contains(&tool), "missing extended tool {tool}"); assert!(!core.contains(&tool)); }
    for tool in ["mcp_list_resources", "mcp_read_resource"] { assert!(!core.contains(&tool) && !extended.contains(&tool), "MCP helpers should be absent without MCP servers"); }
    assert!(!core.contains(&"git_diff")); assert!(!bp["tools"]["extended"].as_array().unwrap().iter().any(|v| v == "git_diff"));
    let (_, out, _) = run_cli(&["blueprint"], &home, &cwd, &[], None).await;
    assert!(out.contains("no provider configured")); assert!(!out.to_lowercase().contains("deepseek"));
    let (code, out, _) = run_cli(&["doctor", "--json"], &home, &cwd, &[], None).await; assert_eq!(code, 1);
    let report: Value = serde_json::from_str(&out).unwrap(); assert_eq!(report["ok"], false);
    let checks = report["checks"].as_array().unwrap();
    assert!(checks.iter().any(|c| c["id"] == "provider" && c["status"] == "fail"));
    assert!(checks.iter().any(|c| c["detail"].as_str().unwrap_or("").to_lowercase().contains("no provider or model configured")));
    assert!(!checks.iter().any(|c| c["detail"].as_str().unwrap_or("").contains("DeepSeek") && c["status"] == "fail"));
    let (code, _, err) = run_cli(&["exec", "hello"], &home, &cwd, &[], None).await; assert_eq!(code, 1); assert!(err.contains("No provider/model configured"));
    let (code, out, _) = run_cli(&["sessions", "list"], &home, &cwd, &[], None).await; assert_eq!(code, 0); assert!(out.contains("No sessions"));
}

#[tokio::test]
async fn cli_configured_blueprint_and_doctor() {
    let (home, cwd) = setup();
    let cfg = json!({"provider":"lab","model":"test-model","providers":{"lab":{"kind":"anthropic-compatible","label":"Anthropic-compatible","baseUrl":"https://example.invalid","models":["test-model"],"enabled":true}}});
    fs::write(home.path().join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
    let (_, out, _) = run_cli(&["blueprint", "--json"], &home, &cwd, &[("HARDEEP_LAB_API_KEY", "sk-cli-placeholder-key")], None).await;
    let bp: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(bp["provider"]["id"], "lab"); assert_eq!(bp["provider"]["kind"], "anthropic-compatible"); assert_eq!(bp["provider"]["model"], "test-model");
    assert_eq!(bp["models"][0]["id"], "lab/test-model");
    let (code, out, _) = run_cli(&["doctor", "--json"], &home, &cwd, &[("HARDEEP_LAB_API_KEY", "sk-cli-placeholder-key")], None).await;
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(code, 0, "{}", out);
    let checks = report["checks"].as_array().unwrap();
    assert!(checks.iter().any(|c| c["id"] == "api-key" && c["status"] == "ok" && c["detail"].as_str().unwrap_or("").contains("sk-c…-key") && c["detail"].as_str().unwrap_or("").contains("env HARDEEP_LAB_API_KEY")));
    assert!(!checks.iter().any(|c| c["id"] == "online"));
    let (code, out, _) = run_cli(&["doctor", "--json"], &home, &cwd, &[], None).await;
    assert_eq!(code, 1);
    let report: Value = serde_json::from_str(&out).unwrap();
    assert!(report["checks"].as_array().unwrap().iter().any(|c| c["id"] == "api-key" && c["status"] == "fail"));
}

#[tokio::test]
async fn cli_config_trust_memory_and_workflows() {
    let (home, cwd) = setup();
    fs::write(cwd.path().join("HARDEEP.md"), "project instructions").unwrap();
    assert_eq!(run_cli(&["config", "set", "theme", "dawn"], &home, &cwd, &[], None).await.0, 0);
    assert_eq!(run_cli(&["config", "set", "context.compactAt", "0.7"], &home, &cwd, &[], None).await.0, 0);
    assert_eq!(run_cli(&["config", "get", "theme"], &home, &cwd, &[], None).await.1.trim(), "dawn");
    assert_eq!(run_cli(&["config", "get", "context.compactAt"], &home, &cwd, &[], None).await.1.trim(), "0.7");
    let (code, _, err) = run_cli(&["config", "set", "apiKey", "sk-nope"], &home, &cwd, &[], None).await; assert_eq!(code, 2); assert!(err.contains("Secrets cannot be stored"));
    let (_, out, _) = run_cli(&["config", "list", "--json"], &home, &cwd, &[], None).await;
    let list: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(list["theme"], "dawn"); assert_eq!(list["providers"], json!({})); assert_eq!(list["provider"], "");
    assert_eq!(list["toolPack"], "all"); assert_eq!(list["schema"], 3);
    assert_eq!(run_cli(&["config", "set", "toolPack", "core"], &home, &cwd, &[], None).await.0, 0);
    assert_eq!(run_cli(&["config", "get", "toolPack"], &home, &cwd, &[], None).await.1.trim(), "core");
    assert!(run_cli(&["trust"], &home, &cwd, &[], None).await.1.contains("Trusted"));
    let (code, out, err) = run_cli(&["memory", "add", "Use tabs in this repo", "--scope", "project", "--json"], &home, &cwd, &[], None).await; assert_eq!(code, 0, "{err}");
    let entry: Value = serde_json::from_str(&out).unwrap(); assert!(entry["id"].as_str().unwrap().starts_with("mem_"));
    let (_, out, _) = run_cli(&["memory", "list", "--json"], &home, &cwd, &[], None).await;
    let mem: Value = serde_json::from_str(&out).unwrap(); assert_eq!(mem.as_array().unwrap().len(), 1); assert_eq!(mem[0]["content"], "Use tabs in this repo");
    assert!(run_cli(&["untrust"], &home, &cwd, &[], None).await.1.contains("Untrusted"));
    let (_, out, _) = run_cli(&["workflow", "list", "--json"], &home, &cwd, &[], None).await;
    let wf: Value = serde_json::from_str(&out).unwrap();
    assert!(wf["workflows"].as_array().unwrap().iter().any(|w| w["name"] == "review"));
    assert!(wf["workflows"].as_array().unwrap().iter().any(|w| w["name"] == "plan"));
    let (code, out, _) = run_cli(&["workflow", "show", "review"], &home, &cwd, &[], None).await; assert_eq!(code, 0); assert!(out.contains("review"));
}

#[tokio::test]
async fn cli_mcp_config_and_pi_package_prompts() {
    let (home, cwd) = setup();
    let (code, out, err) = run_cli(&["mcp", "add", "docs", "--command", "node", "--args", "server.js --flag", "--json"], &home, &cwd, &[], None).await; assert_eq!(code, 0, "{err}");
    let added: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(added["config"], json!({"command":"node","args":["server.js","--flag"],"enabled":true}));
    let cfg: Value = serde_json::from_str(&fs::read_to_string(home.path().join("config.json")).unwrap()).unwrap();
    assert_eq!(cfg["mcp"]["servers"]["docs"]["args"], json!(["server.js","--flag"]));
    let (_, out, _) = run_cli(&["mcp", "remove", "docs"], &home, &cwd, &[], None).await; assert!(out.contains("Removed MCP server \"docs\""));
    let cfg: Value = serde_json::from_str(&fs::read_to_string(home.path().join("config.json")).unwrap()).unwrap();
    assert_eq!(cfg["mcp"]["servers"], json!({}));
    // local Pi-compatible package
    let pkg = cwd.path().join("my-pi-pack");
    fs::create_dir_all(pkg.join("extensions")).unwrap(); fs::create_dir_all(pkg.join("prompts")).unwrap(); fs::create_dir_all(pkg.join("themes")).unwrap(); fs::create_dir_all(pkg.join("skills/hello-skill")).unwrap();
    fs::write(pkg.join("package.json"), json!({"name":"my-pi-pack","version":"1.2.3","keywords":["pi-package"],"pi":{"extensions":["./extensions/*.ts"],"prompts":["./prompts/*.md"],"themes":["./themes/*.json"],"skills":["./skills"]}}).to_string()).unwrap();
    fs::write(pkg.join("extensions/echo.ts"), "export default function activate(api: any) {\n  api.registerCommand('echo-ext', { description: 'echo from package', handler: ({ args }: any) => 'echo:' + (args || '') });\n  api.registerPrompt('inline', { template: 'Inline: $ARGUMENTS' });\n}\n").unwrap();
    fs::write(pkg.join("prompts/review.md"), "---\ndescription: Package review\nargument-hint: <file>\n---\nReview $1. Extra: $ARGUMENTS").unwrap();
    fs::write(pkg.join("themes/lagoon.json"), json!({"name":"lagoon","bg":"#001122","accent":"#33ccbb"}).to_string()).unwrap();
    fs::write(pkg.join("skills/hello-skill/SKILL.md"), "---\ndescription: Says hi\n---\nSay hi to the user.").unwrap();
    let (code, out, err) = run_cli(&["extension", "install", pkg.to_str().unwrap(), "--json"], &home, &cwd, &[], None).await; assert_eq!(code, 0, "{err}");
    let installed: Value = serde_json::from_str(&out).unwrap(); assert_eq!(installed["record"]["name"], "my-pi-pack"); assert_eq!(installed["record"]["type"], "local");
    let (_, out, _) = run_cli(&["extension", "list", "--json"], &home, &cwd, &[], None).await;
    let ext: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(ext["packages"].as_array().unwrap().len(), 1);
    assert!(ext["extensions"][0].as_str().unwrap().ends_with("echo.ts")); assert!(ext["commands"].as_array().unwrap().iter().any(|c| c["name"] == "echo-ext"));
    let prompt_names: Vec<&str> = ext["prompts"].as_array().unwrap().iter().filter_map(|p| p["name"].as_str()).collect();
    assert!(prompt_names.contains(&"review") && prompt_names.contains(&"inline"));
    assert!(ext["themes"].as_array().unwrap().iter().any(|t| t == "lagoon"));
    let (_, out, _) = run_cli(&["extension", "prompt", "list"], &home, &cwd, &[], None).await; assert!(out.contains("review") && out.contains("Package review"));
    let (code, out, err) = run_cli(&["prompt", "review", "src/a.js", "urgent"], &home, &cwd, &[], None).await; assert_eq!(code, 0, "{err}"); assert_eq!(out.trim(), "Review src/a.js. Extra: src/a.js urgent");
    let (_, out, _) = run_cli(&["extension", "prompt", "show", "inline"], &home, &cwd, &[], None).await; assert_eq!(out.trim(), "Inline: $ARGUMENTS");
    let (_, out, _) = run_cli(&["extension", "remove", "my-pi-pack"], &home, &cwd, &[], None).await; assert!(out.contains("Removed my-pi-pack"));
    let (_, out, _) = run_cli(&["extension", "list", "--json"], &home, &cwd, &[], None).await;
    let ext: Value = serde_json::from_str(&out).unwrap(); assert_eq!(ext["packages"].as_array().unwrap().len(), 0);
}

// local provider server for CLI exec + doctor --online
async fn start_local_provider() -> (String, usize, Vec<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap(); let addr = listener.local_addr().unwrap();
    let requests: std::sync::Arc<std::sync::Mutex<Vec<Value>>> = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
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
                let (ctype, body_str, extra) = if method == "GET" && url == "/v1/models" { ("application/json", json!({"object":"list","data":[{"id":"embedding-model"},{"id":"local-model"},{"id":"deepseek-local"}]}).to_string(), String::new()) }
                else if method == "POST" && url == "/v1/chat/completions" {
                    let last = body["messages"].as_array().and_then(|a| a.last()).cloned().unwrap_or(Value::Null);
                    let content = last["content"].as_str().unwrap_or("");
                    let reply = if content.contains("hello local") { "hello from local server" } else if content.contains("second turn") { "resumed reply" } else { "ok" };
                    let sse = [json!({"choices":[{"delta":{"reasoning_content":"local thought"}}]}), json!({"choices":[{"delta":{"content":reply}}]}), json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":120,"completion_tokens":6,"prompt_tokens_details":{"cached_tokens":60}}})].iter().map(|v| format!("data: {v}\n\n")).collect::<String>() + "data: [DONE]\n\n";
                    ("text/event-stream", sse, String::new())
                } else { ("application/json", json!({"error":{"message":"not found"}}).to_string(), String::new()) };
                let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: {ctype}\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n{body_str}", body_str.len());
                let _ = stream.write_all(resp.as_bytes()).await; let _ = stream.flush().await;
            });
        }
    });
    (format!("http://127.0.0.1:{}/v1", addr.port()), 0, Vec::new())
}
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> { haystack.windows(needle.len()).position(|w| w == needle) }

#[tokio::test]
async fn cli_exec_against_local_http_provider_streams_persists_and_resumes() {
    let (home, cwd) = setup();
    let (base, _, _) = start_local_provider().await;
    let flags = ["--trust", "--provider", "local", "--kind", "openai-compatible", "--base-url", base.as_str(), "--model", "local-model", "--api-key", "sk-local-key"];
    // doctor --online
    let mut doctor_args = vec!["doctor", "--online", "--json"]; doctor_args.extend(flags.iter());
    let (code, out, err) = run_cli(&doctor_args, &home, &cwd, &[], None).await;
    assert_eq!(code, 0, "stdout={out}\nstderr={err}");
    let report: Value = serde_json::from_str(&out).unwrap();
    assert!(report["checks"].as_array().unwrap().iter().any(|c| c["id"] == "online" && c["status"] == "ok" && c["detail"].as_str().unwrap_or("").contains("3 models")));
    // exec --jsonl
    let mut args = vec!["exec", "--jsonl"]; args.extend(flags.iter()); args.push("hello local");
    let (code, out, err) = run_cli(&args, &home, &cwd, &[], None).await;
    assert_eq!(code, 0, "stdout={out}\nstderr={err}");
    let events: Vec<Value> = out.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap_or_else(|_| panic!("bad jsonl line: {l}"))).collect();
    let types: Vec<&str> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    assert!(types.contains(&"text_delta") && types.contains(&"assistant_message") && types.contains(&"turn_end"));
    assert!(events.iter().any(|e| e["type"] == "text_delta" && e["delta"].as_str().unwrap_or("").contains("hello from local server")));
    let end = events.iter().rev().find(|e| e["type"] == "turn_end").unwrap();
    assert_eq!(end["status"], "completed"); assert_eq!(end["text"], "hello from local server");
    // session persisted and listed
    let (_, out, _) = run_cli(&["sessions", "list", "--json", "--trust"], &home, &cwd, &[], None).await;
    let sessions: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(sessions.as_array().unwrap().len(), 1);
    let sid = sessions[0]["id"].as_str().unwrap().to_string();
    assert_eq!(sessions[0]["provider"], "local");
    // resume --last and send second turn
    let mut args2 = vec!["exec", "resume", "--last", "--jsonl"]; args2.extend(flags.iter()); args2.push("second turn");
    let (code, out2, err2) = run_cli(&args2, &home, &cwd, &[], None).await;
    assert_eq!(code, 0, "stdout={out2}\nstderr={err2}");
    let events2: Vec<Value> = out2.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap()).collect();
    let end2 = events2.iter().rev().find(|e| e["type"] == "turn_end").unwrap();
    assert_eq!(end2["text"], "resumed reply");
    let (_, out, _) = run_cli(&["sessions", "show", sid.as_str(), "--json", "--trust"], &home, &cwd, &[], None).await;
    let shown: Value = serde_json::from_str(&out).unwrap();
    assert!(shown["messages"].as_array().unwrap().len() >= 4);
    // config + compact/context work
    let (code, out, err) = run_cli(&["context", "--trust", "--json"], &home, &cwd, &[], None).await;
    assert_eq!(code, 0, "stdout={out}\nstderr={err}");
}

#[tokio::test]
async fn cli_exec_runs_past_legacy_48_step_cap_like_pi() {
    let (home, cwd) = setup();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls_server = calls.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break; };
            let calls = calls_server.clone();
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
                let (ctype, body_str) = if method == "GET" && url == "/v1/models" {
                    ("application/json", json!({"object":"list","data":[{"id":"local-model"}]}).to_string())
                } else if method == "POST" && url == "/v1/chat/completions" {
                    let n = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let frames = if n < 50 {
                        vec![
                            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":format!("call_{n}"),"type":"function","function":{"name":"list_dir","arguments":"{}"}}]}}]}),
                            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":40,"completion_tokens":8}}),
                        ]
                    } else {
                        vec![
                            json!({"choices":[{"delta":{"content":"finished after long scan"}}]}),
                            json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":40,"completion_tokens":4}}),
                        ]
                    };
                    let sse = frames.iter().map(|v| format!("data: {v}\n\n")).collect::<String>() + "data: [DONE]\n\n";
                    ("text/event-stream", sse)
                } else { ("application/json", json!({"error":{"message":"not found"}}).to_string()) };
                let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body_str}", body_str.len());
                let _ = stream.write_all(resp.as_bytes()).await; let _ = stream.flush().await;
            });
        }
    });
    let base = format!("http://127.0.0.1:{}/v1", addr.port());
    let args = ["exec", "--jsonl", "--trust", "--provider", "local", "--kind", "openai-compatible", "--base-url", base.as_str(), "--model", "local-model", "--api-key", "sk-local-key", "scan this repository"];
    let (code, out, err) = run_cli(&args, &home, &cwd, &[], None).await;
    assert_eq!(code, 0, "stdout={out}\nstderr={err}");
    let events: Vec<Value> = out.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap()).collect();
    let end = events.iter().rev().find(|e| e["type"] == "turn_end").expect("turn_end event");
    assert_eq!(end["status"], "completed", "long Pi-style run must not stop at the legacy 48-step cap: {end}");
    assert_eq!(end["text"], "finished after long scan");
    assert_eq!(end["steps"], 51);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 51);
}

#[tokio::test]
async fn cli_update_check_and_confirmed_update_command() {
    let (home, cwd) = setup();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break; };
            tokio::spawn(async move {
                let mut buf = [0u8; 4096]; let _ = stream.read(&mut buf).await;
                let body = json!({"tag_name":"v9.9.9","html_url":"https://example.invalid/release"}).to_string();
                let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                let _ = stream.write_all(resp.as_bytes()).await; let _ = stream.flush().await;
            });
        }
    });
    let url = format!("http://127.0.0.1:{}/latest", addr.port());
    let (code, out, err) = run_cli(&["update", "--check", "--json"], &home, &cwd, &[("HARDEEP_UPDATE_CHECK_URL", url.as_str())], None).await;
    assert_eq!(code, 0, "{err}");
    let info: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(info["current"], "0.7.6"); assert_eq!(info["latest"], "9.9.9"); assert_eq!(info["updateAvailable"], true);
    let (code, out, err) = run_cli(&["update"], &home, &cwd, &[("HARDEEP_UPDATE_CHECK_URL", url.as_str()), ("HARDEEP_UPDATE_COMMAND", "printf updated-in-test")], None).await;
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("new version 9.9.9 is available"), "{out}");
    assert!(out.contains("Updated:"), "{out}");
}
