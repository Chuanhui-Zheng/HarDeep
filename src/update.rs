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
