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
