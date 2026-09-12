use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: &str = "0.1.0";

#[derive(Debug, Clone)]
pub struct HarDeepError {
    pub message: String,
    pub code: String,
    pub exit_code: i32,
}

impl HarDeepError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), code: "ERROR".into(), exit_code: 1 }
    }
    pub fn with_code(message: impl Into<String>, code: impl Into<String>, exit_code: i32) -> Self {
        Self { message: message.into(), code: code.into(), exit_code }
    }
    pub fn usage(message: impl Into<String>) -> Self {
        Self::with_code(message, "CLI_USAGE", 2)
    }
}

impl std::fmt::Display for HarDeepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{}", self.message) }
}
impl std::error::Error for HarDeepError {}
pub type Result<T> = std::result::Result<T, HarDeepError>;

impl From<std::io::Error> for HarDeepError {
    fn from(e: std::io::Error) -> Self { Self::new(e.to_string()) }
}
impl From<serde_json::Error> for HarDeepError {
    fn from(e: serde_json::Error) -> Self { Self::new(format!("Invalid JSON: {e}")) }
}

// ── util ────────────────────────────────────────────────────────────────
pub fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis()
}
pub fn now_secs() -> u64 { now_ms() as u64 / 1000 }

pub fn now_iso() -> String {
    let secs = now_secs() as i64;
    let (y, mo, d, h, mi, s) = civil_from_unix(secs);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z", y, mo, d, h, mi, s)
}

fn civil_from_unix(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, (rem / 3600) as u32, ((rem % 3600) / 60) as u32, (rem % 60) as u32)
}

pub fn parse_iso_to_secs(s: &str) -> Option<i64> {
    // Accepts YYYY-MM-DDTHH:MM:SS(.sss)?(Z|+hh:mm)
    if s.len() < 19 { return None; }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let mo: u32 = s.get(5..7)?.parse().ok()?;
    let d: u32 = s.get(8..10)?.parse().ok()?;
    let h: i64 = s.get(11..13)?.parse().ok()?;
    let mi: i64 = s.get(14..16)?.parse().ok()?;
    let se: i64 = s.get(17..19)?.parse().ok()?;
    let days = days_from_civil(y, mo, d);
    let mut total = days * 86400 + h * 3600 + mi * 60 + se;
    let rest = s.get(19..).unwrap_or("");
    if let Some(idx) = rest.find('+') {
        if let Some(tz) = rest.get(idx + 1..idx + 6) {
            if let Some((hh, mm)) = tz.split_once(':') {
                if let (Ok(hh), Ok(mm)) = (hh.parse::<i64>(), mm.parse::<i64>()) { total -= hh * 3600 + mm * 60; }
            }
        }
    } else if let Some(idx) = rest.rfind('-') {
        if idx >= 1 {
            if let Some(tz) = rest.get(idx + 1..idx + 6) {
                if let Some((hh, mm)) = tz.split_once(':') {
                    if let (Ok(hh), Ok(mm)) = (hh.parse::<i64>(), mm.parse::<i64>()) { total += hh * 3600 + mm * 60; }
                }
            }
        }
    }
    Some(total)
}

