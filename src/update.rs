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
