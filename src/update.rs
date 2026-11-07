use crate::core::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub update_available: bool,
    pub release_url: String,
    pub error: Option<String>,
    #[serde(skip)] pub checked_online: bool,
}
impl UpdateInfo {
    pub fn to_json(&self) -> Value {
        json!({"current": self.current, "latest": self.latest, "updateAvailable": self.update_available, "releaseUrl": self.release_url, "error": self.error})
    }
    pub fn message(&self) -> String {
        if let Some(err) = &self.error { return format!("HarDeep {} · update check unavailable: {err}", self.current); }
        if self.update_available {
            format!("HarDeep {} · new version {} is available ({}). Run `hardeep update` or answer yes in the TUI.", self.current, self.latest.as_deref().unwrap_or("?"), self.release_url)
        } else {
            format!("HarDeep {} is up to date (latest {}).", self.current, self.latest.as_deref().unwrap_or(&self.current))
        }
    }
}

fn parse_version(s: &str) -> Vec<u64> {
    s.trim().trim_start_matches('v').split('.').map(|p| p.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("0").parse::<u64>().unwrap_or(0)).collect()
}
pub fn is_newer(latest: &str, current: &str) -> bool {
    let a = parse_version(latest); let b = parse_version(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0); let y = b.get(i).copied().unwrap_or(0);
        if x != y { return x > y; }
    }
    false
}

pub async fn check_for_update() -> UpdateInfo {
    let _ = rustls::crypto::ring::default_provider().install_default();
    crate::provider::install_crypto();
    let current = VERSION.to_string();
    let url = std::env::var("HARDEEP_UPDATE_CHECK_URL").unwrap_or_else(|_| "https://api.github.com/repos/Chuanhui-Zheng/HarDeep/releases/latest".into());
    let release_url = "https://github.com/Chuanhui-Zheng/HarDeep/releases/latest".to_string();
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(4)).connect_timeout(Duration::from_secs(2)).build() { Ok(c) => c, Err(e) => return UpdateInfo { current, latest: None, update_available: false, release_url, error: Some(e.to_string()), checked_online: false } };
    match client.get(&url).header("User-Agent", format!("hardeep/{VERSION}")).header("Accept", "application/vnd.github+json").send().await {
        Ok(resp) if resp.status().is_success() => {
            match resp.json::<Value>().await {
                Ok(v) => {
                    let tag = v.get("tag_name").and_then(Value::as_str).map(|s| s.trim_start_matches('v').to_string())
                        .or_else(|| v.get("version").and_then(Value::as_str).map(|s| s.trim_start_matches('v').to_string()));
                    match tag {
                        Some(latest) => {
                            let available = is_newer(&latest, &current);
                            let link = v.get("html_url").and_then(Value::as_str).map(String::from).unwrap_or(release_url.clone());
                            UpdateInfo { current, latest: Some(latest), update_available: available, release_url: link, error: None, checked_online: true }
                        }
                        None => UpdateInfo { current, latest: None, update_available: false, release_url, error: Some("release response has no tag_name".into()), checked_online: true },
                    }
                }
                Err(e) => UpdateInfo { current, latest: None, update_available: false, release_url, error: Some(e.to_string()), checked_online: true },
            }
        }
        Ok(resp) => UpdateInfo { current, latest: None, update_available: false, release_url, error: Some(format!("HTTP {}", resp.status().as_u16())), checked_online: true },
        Err(e) => UpdateInfo { current, latest: None, update_available: false, release_url, error: Some(e.to_string()), checked_online: false },
    }
}

pub async fn perform_update() -> Result<String> {
    let custom = std::env::var("HARDEEP_UPDATE_COMMAND").ok().filter(|s| !s.trim().is_empty());
    let command = custom.clone().unwrap_or_else(|| "npm install -g github:Chuanhui-Zheng/HarDeep".into());
    let platform = if cfg!(target_os = "windows") { "win32" } else if cfg!(target_os = "macos") { "darwin" } else { "linux" };
    let (shell, mut args) = crate::tools::shell_for_platform(platform);
    args.push(command.clone());
    let started = std::time::Instant::now();
    let mut cmd = tokio::process::Command::new(&shell);
    cmd.args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    let child = cmd.spawn().map_err(|e| HarDeepError::new(format!("Failed to start update command: {e}")))?;
    let out = tokio::time::timeout(Duration::from_secs(180), child.wait_with_output()).await.map_err(|_| HarDeepError::new("Update command timed out after 180s"))?.map_err(|e| HarDeepError::new(e.to_string()))?;
    if out.status.success() {
        Ok(format!("Updated: `{command}` finished in {}. Restart hardeep to use the new version.", format_duration(started.elapsed().as_millis() as f64)))
    } else {
        let tail = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        Err(HarDeepError::new(format!("Update command failed: {}", tail.trim().chars().rev().take(600).collect::<String>().chars().rev().collect::<String>())))
    }
}

// pre-v0.9.0 baseline revision
