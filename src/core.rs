use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: &str = "0.7.5";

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
pub fn current_year() -> i64 { civil_from_unix(now_secs() as i64).0 }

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

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn format_clock(iso: Option<&str>) -> String {
    if let Some(s) = iso {
        if s.len() >= 16 && s.as_bytes().get(13) == Some(&b':') {
            return s.get(11..16).unwrap_or("--:--").to_string();
        }
    }
    let (_, _, _, h, mi, _) = civil_from_unix(now_secs() as i64);
    format!("{:02}:{:02}", h, mi)
}

pub fn sha256_hex(value: impl AsRef<[u8]>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_ref());
    hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}
pub fn short_hash(value: impl AsRef<[u8]>, length: usize) -> String {
    sha256_hex(value).chars().take(length).collect()
}

pub fn random_id(prefix: &str, bytes: usize) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut buf = vec![0u8; bytes];
    getrandom_bytes(&mut buf);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    if buf.iter().all(|b| *b == 0) {
        let x = now_ms() as u64 ^ (n.wrapping_mul(0x9E3779B97F4A7C15)) ^ (std::process::id() as u64);
        for (i, b) in buf.iter_mut().enumerate() { *b = ((x >> ((i * 7) % 56)) & 0xff) as u8; }
    }
    let hex: String = buf.iter().map(|b| format!("{:02x}", b)).collect();
    format!("{}{}", prefix, hex)
}

fn getrandom_bytes(buf: &mut [u8]) {
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        if std::io::Read::read_exact(&mut f, buf).is_ok() { return; }
    }
    let x = now_ms() as u64 ^ (std::process::id() as u64) << 32;
    for (i, b) in buf.iter_mut().enumerate() { *b = ((x >> ((i * 11) % 64)) & 0xff) as u8; }
}

pub fn b64_encode(data: &[u8]) -> String { base64::engine::general_purpose::STANDARD.encode(data) }

pub fn clamp_f64(v: f64, lo: f64, hi: f64) -> f64 { v.max(lo).min(hi) }

pub fn truncate_end(text: &str, max_chars: usize, marker: &str) -> String {
    if text.chars().count() <= max_chars { return text.to_string(); }
    let keep = max_chars.saturating_sub(marker.chars().count());
    format!("{}{}", text.chars().take(keep).collect::<String>(), marker)
}
pub fn truncate_middle(text: &str, max_chars: usize, marker: &str) -> String {
    let count = text.chars().count();
    if count <= max_chars { return text.to_string(); }
    let keep = max_chars.saturating_sub(marker.chars().count());
    let head = (keep as f64 * 0.62).ceil() as usize;
    let tail = keep.saturating_sub(head);
    let h: String = text.chars().take(head).collect();
    let t: String = text.chars().skip(count - tail).collect();
    format!("{h}{marker}{t}")
}

pub fn format_tokens(count: f64) -> String {
    let n = if count.is_finite() { count } else { 0.0 };
    let a = n.abs();
    if a >= 1_000_000.0 { format!("{:.2}M", n / 1_000_000.0) }
    else if a >= 100_000.0 { format!("{:.0}k", n / 1_000.0) }
    else if a >= 10_000.0 { format!("{:.1}k", n / 1_000.0) }
    else if a >= 1_000.0 { format!("{:.2}k", n / 1_000.0) }
    else { format!("{}", n.round() as i64) }
}

pub fn compact_token(value: f64) -> String {
    let n = value.max(0.0);
    let fmt = |v: f64| if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{:.1}", v) };
    if n >= 1_000_000.0 { format!("{}M", fmt((n / 1_000_000.0 * 10.0).round() / 10.0)) }
    else if n >= 1_000.0 { format!("{}k", fmt((n / 1_000.0 * 10.0).round() / 10.0)) }
    else { format!("{}", n.round() as i64) }
}

pub fn format_duration(ms: f64) -> String {
    let value = ms.max(0.0);
    if value < 1000.0 { format!("{}ms", value.round() as i64) }
    else if value < 60_000.0 { format!("{:.2}s", value / 1000.0) }
    else {
        let minutes = (value / 60_000.0).floor() as i64;
        let seconds = ((value % 60_000.0) / 1000.0).round() as i64;
        format!("{}m{:02}s", minutes, seconds)
    }
}

pub fn title_from_prompt(content: &Value, max_len: usize) -> String {
    let text = content_to_text_light(content);
    let compact: String = text.chars().map(|c| if "#>*`[]()".contains(c) { ' ' } else { c }).collect();
    let compact = compact.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() { return "Untitled session".into(); }
    if compact.chars().count() <= max_len { compact }
    else {
        let cut: String = compact.chars().take(max_len.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

fn content_to_text_light(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| {
            if let Some(s) = p.as_str() { Some(s.to_string()) }
            else if p.get("type").and_then(Value::as_str) == Some("text") { p.get("text").and_then(Value::as_str).map(|s| s.to_string()) }
            else { None }
        }).collect::<Vec<_>>().join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn normalize_newlines(text: &str) -> String { text.replace("\r\n", "\n").replace('\r', "\n") }

pub fn strip_ansi(text: &str) -> String {
    regex::Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").unwrap().replace_all(text, "").into_owned()
}

pub fn parse_args_line(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in line.chars() {
        if escaped { cur.push(ch); escaped = false; continue; }
        if ch == '\\' && quote != Some('\'') { escaped = true; continue; }
        if let Some(q) = quote {
            if ch == q { quote = None; } else { cur.push(ch); }
            continue;
        }
        if ch == '"' || ch == '\'' { quote = Some(ch); continue; }
        if ch.is_whitespace() {
            if !cur.is_empty() { args.push(std::mem::take(&mut cur)); }
            continue;
        }
        cur.push(ch);
    }
    if !cur.is_empty() { args.push(cur); }
    args
}

pub fn is_path_inside(parent: &Path, child: &Path) -> bool {
    let p = normalize_path(parent);
    let c = normalize_path(child);
    c == p || c.starts_with(&p)
}
pub fn normalize_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        use std::path::Component::*;
        match comp {
            Prefix(p) => out.push(p.as_os_str()),
            RootDir => out.push("/"),
            CurDir => {}
            ParentDir => { out.pop(); }
            Normal(p) => out.push(p),
        }
    }
    out
}
pub fn real_or_normal(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| normalize_path(path))
}
pub fn display_path(target: &Path, cwd: &Path) -> String {
    let rel = pathdiff(target, cwd);
    if let Some(r) = rel { if !r.starts_with("..") { return r; } }
    target.to_string_lossy().to_string()
}
fn pathdiff(target: &Path, base: &Path) -> Option<String> {
    let t = normalize_path(target);
    let b = normalize_path(base);
    if let Ok(stripped) = t.strip_prefix(&b) {
        let s = stripped.to_string_lossy().replace('\\', "/");
        Some(if s.is_empty() { ".".into() } else { s })
    } else { None }
}

pub fn atomic_write(file: &Path, data: &[u8], mode: u32) -> Result<()> {
    if let Some(dir) = file.parent() { fs::create_dir_all(dir)?; }
    let tmp = file.with_file_name(format!(".{}.{}.{}.tmp", file.file_name().unwrap_or_default().to_string_lossy(), std::process::id(), random_id("", 4)));
    {
        let mut f = fs::OpenOptions::new().create_new(true).write(true).open(&tmp)?;
        f.write_all(data)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode));
    }
    fs::rename(&tmp, file)?;
    Ok(())
}

pub fn read_json_file(file: &Path) -> Result<Option<Value>> {
    match fs::read_to_string(file) {
        Ok(s) => Ok(Some(serde_json::from_str(&s)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn json_pretty(value: &Value) -> String { serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".into()) }

// ── paths ───────────────────────────────────────────────────────────────
pub fn default_home() -> PathBuf {
    if let Some(v) = std::env::var_os("HOME") { return PathBuf::from(v).join(".hardeep"); }
    if let Some(v) = std::env::var_os("USERPROFILE") { return PathBuf::from(v).join(".hardeep"); }
    PathBuf::from(".hardeep")
}
pub fn hardeep_home(override_home: Option<&str>) -> PathBuf {
    if let Some(v) = override_home { if !v.is_empty() { return normalize_path(Path::new(v)); } }
    if let Ok(v) = std::env::var("HARDEEP_HOME") { if !v.is_empty() { return normalize_path(Path::new(&v)); } }
    default_home()
}
#[derive(Debug, Clone)]
pub struct HomePaths {
    pub home: PathBuf,
    pub config: PathBuf,
    pub auth: PathBuf,
    pub trust: PathBuf,
    pub goals: PathBuf,
    pub memory: PathBuf,
    pub sessions: PathBuf,
    pub cache: PathBuf,
    pub summaries: PathBuf,
    pub checkpoints: PathBuf,
    pub user_workflows: PathBuf,
    pub user_skills: PathBuf,
    pub logs: PathBuf,
}
pub fn home_paths(home: &Path) -> HomePaths {
    HomePaths {
        home: home.to_path_buf(),
        config: home.join("config.json"),
        auth: home.join("auth.json"),
        trust: home.join("trust.json"),
        goals: home.join("goals.json"),
        memory: home.join("memory.jsonl"),
        sessions: home.join("sessions"),
        cache: home.join("cache"),
        summaries: home.join("cache").join("summaries"),
        checkpoints: home.join("checkpoints").join("objects"),
        user_workflows: home.join("workflows"),
        user_skills: home.join("skills"),
        logs: home.join("logs"),
    }
}
#[derive(Debug, Clone)]
pub struct ProjectPaths {
    pub root: PathBuf,
    pub state: PathBuf,
    pub config: PathBuf,
    pub memory: PathBuf,
    pub skills: PathBuf,
    pub agents: PathBuf,
    pub workflows: PathBuf,
}
pub fn project_paths(cwd: &Path) -> ProjectPaths {
    let root = normalize_path(cwd);
    let state = root.join(".hardeep");
    ProjectPaths {
        root: root.clone(), state: state.clone(), config: state.join("config.json"), memory: state.join("memory.jsonl"),
        skills: state.join("skills"), agents: state.join("agents"), workflows: state.join("workflows"),
    }
}
pub fn ensure_home(home: &Path) -> Result<HomePaths> {
    let paths = home_paths(home);
    for d in [&paths.home, &paths.sessions, &paths.summaries, &paths.checkpoints, &paths.user_workflows, &paths.user_skills] {
        fs::create_dir_all(d)?;
    }
    Ok(paths)
}

pub fn expand_tilde(input: &str) -> PathBuf {
    if input == "~" { return default_home().parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from(input)); }
    if let Some(rest) = input.strip_prefix("~/") {
        if let Some(h) = default_home().parent() { return h.join(rest); }
    }
    PathBuf::from(input)
}

// ── glob ────────────────────────────────────────────────────────────────
pub fn glob_to_regex(glob: &str, path_mode: bool) -> regex::Regex {
    let norm = glob.replace('\\', "/");
    let chars: Vec<char> = norm.chars().collect();
    let mut re = String::from("^");
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '*' {
            if i + 1 < chars.len() && chars[i + 1] == '*' {
                if path_mode && i + 2 < chars.len() && chars[i + 2] == '/' {
                    re.push_str("(?:.*/)?"); i += 3; continue;
                }
                re.push_str(".*"); i += 2; continue;
            }
            re.push_str(if path_mode { "[^/]*" } else { ".*" }); i += 1; continue;
        }
        if c == '?' { re.push_str(if path_mode { "[^/]" } else { "." }); i += 1; continue; }
        if c == '[' {
            if let Some(end_rel) = chars[i + 1..].iter().position(|&x| x == ']') {
                let end = i + 1 + end_rel;
                if end > i + 1 {
                    let mut cls: String = chars[i + 1..end].iter().collect();
                    if cls.starts_with('!') { cls = format!("^{}", &cls[1..]); }
                    re.push('['); re.push_str(&cls.replace('\\', "\\\\")); re.push(']');
                    i = end + 1; continue;
                }
            }
        }
        if c == '{' {
            if let Some(end_rel) = chars[i + 1..].iter().position(|&x| x == '}') {
                let end = i + 1 + end_rel;
                if end > i + 1 {
                    let opts: Vec<String> = chars[i + 1..end].iter().collect::<String>().split(',').map(|part| regex::escape(part)).collect();
                    re.push_str("(?:"); re.push_str(&opts.join("|")); re.push(')');
                    i = end + 1; continue;
                }
            }
        }
        re.push_str(&regex::escape(&c.to_string()));
        i += 1;
    }
    re.push('$');
    regex::RegexBuilder::new(&re).dot_matches_new_line(true).build().unwrap_or_else(|_| regex::Regex::new("^$").unwrap())
}
pub fn normalize_search_glob(pattern: &str) -> String {
    let raw = pattern.replace('\\', "/").trim_start_matches("./").to_string();
    if raw.is_empty() { return "**".into(); }
    if !raw.contains('/') && !raw.starts_with("**") { format!("**/{raw}") } else { raw }
}

// ── config / models ─────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextConfig {
    #[serde(default = "d_compact_at")] pub compact_at: f64,
    /// Auto-compaction token threshold. 0 falls back to the compactAt ratio.
    #[serde(default = "d_compact_tokens")] pub compact_at_tokens: u64,
    #[serde(default = "d_critical_at")] pub critical_at: f64,
    #[serde(default = "d_target")] pub target: f64,
    #[serde(default = "d_capsule_chars")] pub capsule_chars: usize,
    #[serde(default = "d_duplicate_chars")] pub duplicate_chars: usize,
    #[serde(default = "d_fold_min")] pub fold_min_messages: usize,
    #[serde(default = "d_fold_max")] pub fold_max_chars: usize,
    #[serde(default = "d_summary_max")] pub summary_max_tokens: usize,
    #[serde(default = "d_max_folds")] pub max_folds: usize,
    #[serde(default = "d_fold_budget")] pub fold_budget_ratio: f64,
    #[serde(default = "d_true")] pub cache_aware: bool,
    #[serde(default = "d_defer")] pub defer_growth: f64,
    #[serde(default = "d_recent")] pub preserve_recent_ratio: f64,
}
fn d_compact_at() -> f64 { 0.68 } fn d_compact_tokens() -> u64 { 800_000 } fn d_critical_at() -> f64 { 0.86 } fn d_target() -> f64 { 0.32 }
fn d_capsule_chars() -> usize { 2600 } fn d_duplicate_chars() -> usize { 160 } fn d_fold_min() -> usize { 4 }
fn d_fold_max() -> usize { 64000 } fn d_summary_max() -> usize { 1200 } fn d_max_folds() -> usize { 24 }
fn d_fold_budget() -> f64 { 0.32 } fn d_true() -> bool { true } fn d_defer() -> f64 { 0.08 } fn d_recent() -> f64 { 0.16 }
impl Default for ContextConfig {
    fn default() -> Self {
        Self { compact_at: 0.68, compact_at_tokens: 800_000, critical_at: 0.86, target: 0.32, capsule_chars: 2600, duplicate_chars: 160,
            fold_min_messages: 4, fold_max_chars: 64000, summary_max_tokens: 1200, max_folds: 24,
            fold_budget_ratio: 0.32, cache_aware: true, defer_growth: 0.08, preserve_recent_ratio: 0.16 }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PriceTier {
    pub input_hit: f64,
    pub input_miss: f64,
    pub output: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricing {
    /// USD per 1M input tokens on a cache hit (off-peak by default).
    pub input_hit: f64,
    /// USD per 1M input tokens on a cache miss (off-peak by default).
    pub input_miss: f64,
    /// USD per 1M output tokens (off-peak by default).
    pub output: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak: Option<PriceTier>,
    #[serde(default = "d_usd")] pub currency: String,
}
fn d_usd() -> String { "USD".into() }
impl ModelPricing {
    pub fn tier(&self, peak: bool) -> PriceTier {
        if peak {
            if let Some(p) = &self.peak { return p.clone(); }
        }
        PriceTier { input_hit: self.input_hit, input_miss: self.input_miss, output: self.output }
    }
}
pub fn builtin_model_pricing(model_id: &str) -> Option<ModelPricing> {
    match model_id.rsplit_once('/').map(|(_, m)| m).unwrap_or(model_id) {
        "deepseek-flash" | "deepseek-v4.1-flash" => Some(ModelPricing {
            input_hit: 0.003, input_miss: 0.15, output: 0.60,
            peak: Some(PriceTier { input_hit: 0.006, input_miss: 0.30, output: 1.20 }),
            currency: "USD".into(),
        }),
        "deepseek-v4-pro" => Some(ModelPricing {
            input_hit: 0.022, input_miss: 0.66, output: 1.98,
            peak: Some(PriceTier { input_hit: 0.044, input_miss: 1.32, output: 3.96 }),
            currency: "USD".into(),
        }),
        _ => None,
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PricingConfig {
    #[serde(default)] pub models: BTreeMap<String, ModelPricing>,
}
impl PricingConfig { pub fn is_empty(&self) -> bool { self.models.is_empty() } }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRuntimeConfig {
    #[serde(default = "d_retries")] pub max_retries: usize,
    #[serde(default = "d_base_delay")] pub base_delay_ms: u64,
    #[serde(default = "d_max_delay")] pub max_delay_ms: u64,
    #[serde(default = "d_idle")] pub stream_idle_ms: u64,
}
fn d_retries() -> usize { 3 } fn d_base_delay() -> u64 { 500 } fn d_max_delay() -> u64 { 15000 } fn d_idle() -> u64 { 300000 }
impl Default for ProviderRuntimeConfig { fn default() -> Self { Self { max_retries: 3, base_delay_ms: 500, max_delay_ms: 15000, stream_idle_ms: 300000 } } }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxConfig {
    #[serde(default = "d_true")] pub enabled: bool,
    #[serde(default)] pub network: bool,
    #[serde(default)] pub writable_paths: Vec<String>,
}
impl Default for SandboxConfig { fn default() -> Self { Self { enabled: true, network: false, writable_paths: vec![] } } }
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRule { #[serde(default = "d_star")] pub tool: String, #[serde(default = "d_star")] pub pattern: String, #[serde(default)] pub decision: String }
fn d_star() -> String { "*".into() }
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApprovalConfig { #[serde(default)] pub rules: Vec<ApprovalRule> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecConfig { #[serde(default = "d_max_steps")] pub max_steps: usize, #[serde(default = "d_verify")] pub verifier_rounds: usize }
// 0 = unlimited (Pi-style): the turn ends when the model stops calling tools,
// returns a final answer, aborts, or hits an error. A positive value restores
// an optional hard safety cap for callers that want one.
fn d_max_steps() -> usize { 0 } fn d_verify() -> usize { 2 }
impl Default for ExecConfig { fn default() -> Self { Self { max_steps: 0, verifier_rounds: 2 } } }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalsConfig { #[serde(default = "d_auto_turns")] pub max_auto_turns: usize, #[serde(default)] pub default_token_budget: u64 }
fn d_auto_turns() -> usize { 12 }
impl Default for GoalsConfig { fn default() -> Self { Self { max_auto_turns: 12, default_token_budget: 0 } } }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentsConfig {
    #[serde(default = "d_one")] pub max_depth: usize,
    #[serde(default = "d_non_thinking_roles")] pub non_thinking_roles: Vec<String>,
}
fn d_one() -> usize { 1 }
fn d_non_thinking_roles() -> Vec<String> { vec!["explorer".into(), "reviewer".into()] }
impl Default for SubagentsConfig { fn default() -> Self { Self { max_depth: 1, non_thinking_roles: d_non_thinking_roles() } } }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheConfig { #[serde(default = "d_true")] pub summaries: bool, #[serde(default = "d_max_entries")] pub max_entries: usize, #[serde(default = "d_ttl")] pub ttl_days: u64 }
fn d_max_entries() -> usize { 256 } fn d_ttl() -> u64 { 30 }
impl Default for CacheConfig { fn default() -> Self { Self { summaries: true, max_entries: 256, ttl_days: 30 } } }
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuiConfig { #[serde(default)] pub reduce_motion: bool }
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct McpConfig { #[serde(default)] pub servers: BTreeMap<String, Value> }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsConfig {
    #[serde(default = "d_true")] pub enabled: bool,
    #[serde(default)] pub dirs: Vec<String>,
    #[serde(default)] pub packages: Vec<Value>,
}
impl Default for ExtensionsConfig { fn default() -> Self { Self { enabled: true, dirs: vec![], packages: vec![] } } }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultimodalConfig {
    #[serde(default = "d_max_images")] pub max_images: usize,
    #[serde(default = "d_max_image_bytes")] pub max_image_bytes: usize,
    #[serde(default = "d_max_doc_bytes")] pub max_document_bytes: usize,
}
fn d_max_images() -> usize { 6 } fn d_max_image_bytes() -> usize { 5_000_000 } fn d_max_doc_bytes() -> usize { 30_000_000 }
impl Default for MultimodalConfig { fn default() -> Self { Self { max_images: 6, max_image_bytes: 5_000_000, max_document_bytes: 30_000_000 } } }
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    #[serde(default = "d_auto")] pub kind: String,
    #[serde(default)] pub label: String,
    #[serde(default)] pub base_url: String,
    #[serde(default = "d_true")] pub enabled: bool,
    #[serde(default)] pub models: Vec<String>,
    #[serde(default)] pub model_meta: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub api_key_env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub use_generic_key_env: Option<bool>,
    #[serde(flatten)] pub extra: BTreeMap<String, Value>,
}
fn d_auto() -> String { "auto".into() }
impl Default for ProviderConfig {
    fn default() -> Self { Self { kind: "auto".into(), label: String::new(), base_url: String::new(), enabled: true, models: vec![], model_meta: BTreeMap::new(), api_key_env: None, use_generic_key_env: None, extra: BTreeMap::new() } }
}

pub const CONFIG_SCHEMA: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default = "d_config_version")] pub version: u32,
    #[serde(default)] pub provider: String,
    #[serde(default)] pub model: String,
    #[serde(default)] pub reasoning_effort: String,
    #[serde(default = "d_mode")] pub mode: String,
    #[serde(default = "d_theme")] pub theme: String,
    #[serde(default = "d_toolpack")] pub tool_pack: String,
    #[serde(default = "d_color")] pub color: String,
    #[serde(default)] pub providers: BTreeMap<String, ProviderConfig>,
    #[serde(default)] pub context: ContextConfig,
    #[serde(default)] pub provider_runtime: ProviderRuntimeConfig,
    #[serde(default)] pub sandbox: SandboxConfig,
    #[serde(default)] pub approval: ApprovalConfig,
    #[serde(default)] pub exec: ExecConfig,
    #[serde(default)] pub goals: GoalsConfig,
    #[serde(default)] pub subagents: SubagentsConfig,
    #[serde(default)] pub cache: CacheConfig,
    #[serde(default)] pub tui: TuiConfig,
    #[serde(default)] pub mcp: McpConfig,
    #[serde(default)] pub extensions: ExtensionsConfig,
    #[serde(default)] pub multimodal: MultimodalConfig,
    #[serde(default, skip_serializing_if = "PricingConfig::is_empty")] pub pricing: PricingConfig,
    #[serde(default)] pub models: BTreeMap<String, Value>,
    #[serde(default = "d_schema")] pub schema: u32,
    #[serde(flatten)] pub extra: BTreeMap<String, Value>,
}
fn d_config_version() -> u32 { 1 } fn d_mode() -> String { "auto-edit".into() } fn d_theme() -> String { "abyss".into() }
fn d_toolpack() -> String { "all".into() } fn d_color() -> String { "auto".into() } fn d_schema() -> u32 { CONFIG_SCHEMA }
impl Default for Config {
    fn default() -> Self {
        Self { version: 1, provider: String::new(), model: String::new(), reasoning_effort: String::new(), mode: "auto-edit".into(),
            theme: "abyss".into(), tool_pack: "all".into(), color: "auto".into(), providers: BTreeMap::new(), context: ContextConfig::default(),
            provider_runtime: ProviderRuntimeConfig::default(), sandbox: SandboxConfig::default(), approval: ApprovalConfig::default(),
            exec: ExecConfig::default(), goals: GoalsConfig::default(), subagents: SubagentsConfig::default(), cache: CacheConfig::default(),
            tui: TuiConfig::default(), mcp: McpConfig::default(), extensions: ExtensionsConfig::default(), multimodal: MultimodalConfig::default(),
            pricing: PricingConfig::default(), models: BTreeMap::new(), schema: CONFIG_SCHEMA, extra: BTreeMap::new() }
    }
}

pub const PROVIDER_KINDS: [&str; 5] = ["auto", "openai-compatible", "anthropic-compatible", "deepseek", "gemini"];
pub const MODES: [&str; 4] = ["plan", "suggest", "auto-edit", "full-auto"];

pub fn provider_kind_label(kind: &str) -> &'static str {
    match kind {
        "openai-compatible" => "OpenAI-compatible",
        "anthropic-compatible" => "Anthropic-compatible",
        "deepseek" => "DeepSeek official",
        "gemini" => "Gemini",
        _ => "Auto-detect",
    }
}
pub fn provider_kind_base_url(kind: &str) -> &'static str {
    match kind {
        "anthropic-compatible" => "https://api.anthropic.com",
        "deepseek" => "https://api.deepseek.com",
        "gemini" => "https://generativelanguage.googleapis.com",
        _ => "",
    }
}
pub fn provider_kind_key_env(kind: &str) -> &'static str {
    match kind {
        "anthropic-compatible" => "ANTHROPIC_API_KEY",
        "deepseek" => "DEEPSEEK_API_KEY",
        "gemini" => "GEMINI_API_KEY",
        _ => "HARDEEP_API_KEY",
    }
}

pub fn deep_merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            for (k, v) in o {
                if matches!(k.as_str(), "__proto__" | "prototype" | "constructor") { continue; }
                if let Some(bv) = b.get_mut(k) {
                    if bv.is_object() && v.is_object() { deep_merge(bv, v); } else { *bv = v.clone(); }
                } else { b.insert(k.clone(), v.clone()); }
            }
        }
        (b, o) => *b = o.clone(),
    }
}

pub fn normalize_config(raw: &Value) -> Config {
    let raw_schema = raw.get("schema").and_then(Value::as_u64).unwrap_or(1);
    let legacy_schema = raw_schema < CONFIG_SCHEMA as u64;
    let mut base = serde_json::to_value(Config::default()).unwrap();
    deep_merge(&mut base, raw);
    let mut cfg: Config = serde_json::from_value(base).unwrap_or_default();
    if raw_schema < 2 {
        // v1 persisted the old minimal default ("core"). Upgrade that default so every
        // extended tool (web_fetch, agent, OCR, ...) is available out of the box, while
        // preserving explicit selective packs such as "core+web_fetch".
        if cfg.tool_pack.trim() == "core" { cfg.tool_pack = "all".into(); }
    }
    if raw_schema < 3 && cfg.exec.max_steps == 48 {
        // v2 persisted the old default step cap. Pi-style turns run until the
        // model stops calling tools; migrate the saved default to unlimited.
        cfg.exec.max_steps = 0;
    }
    if legacy_schema { cfg.schema = CONFIG_SCHEMA; }
    // providers come from raw only; never invent one
    let mut providers = BTreeMap::new();
    if let Some(obj) = raw.get("providers").and_then(Value::as_object) {
        for (id, v) in obj {
            let id = id.trim().to_string();
            if id.is_empty() || !v.is_object() { continue; }
            let mut p: ProviderConfig = serde_json::from_value(v.clone()).unwrap_or_default();
            if !PROVIDER_KINDS.contains(&p.kind.as_str()) { p.kind = "auto".into(); }
            if p.label.is_empty() { p.label = provider_kind_label(&p.kind).into(); }
            p.base_url = p.base_url.trim().trim_end_matches('/').to_string();
            let mut models = Vec::new();
            for m in &p.models {
                let clean = m.rsplit_once('/').map(|(_, m)| m).unwrap_or(m).trim().to_string();
                if !clean.is_empty() && !models.contains(&clean) { models.push(clean); }
            }
            p.models = models;
            providers.insert(id, p);
        }
    }
    cfg.providers = providers;
    if !cfg.provider.is_empty() && !cfg.providers.contains_key(&cfg.provider) { cfg.provider.clear(); cfg.model.clear(); }
    if cfg.provider.is_empty() {
        for (id, p) in &cfg.providers {
            if p.enabled && !p.models.is_empty() { cfg.provider = id.clone(); cfg.model = p.models[0].clone(); break; }
        }
    }
    if !cfg.provider.is_empty() {
        if let Some(p) = cfg.providers.get(&cfg.provider) {
            if !p.models.contains(&cfg.model) { cfg.model = p.models.first().cloned().unwrap_or_default(); }
            if cfg.model.is_empty() { cfg.provider.clear(); }
        }
    } else { cfg.model.clear(); }
    // clamp context options
    let c = &mut cfg.context;
    for v in [&mut c.compact_at, &mut c.critical_at, &mut c.target, &mut c.defer_growth, &mut c.fold_budget_ratio, &mut c.preserve_recent_ratio] {
        if !v.is_finite() || *v <= 0.0 { *v = 0.1; }
        *v = clamp_f64(*v, 0.001, 0.999);
    }
    c.compact_at_tokens = c.compact_at_tokens.min(20_000_000);
    c.capsule_chars = c.capsule_chars.max(800);
    c.duplicate_chars = c.duplicate_chars.max(40);
    c.fold_min_messages = c.fold_min_messages.max(2);
    c.fold_max_chars = c.fold_max_chars.max(4000);
    c.summary_max_tokens = c.summary_max_tokens.max(128);
    c.max_folds = c.max_folds.max(3);
    cfg
}

pub fn valid_tool_pack(pack: &str) -> bool {
    let p = pack.trim();
    if p == "core" || p == "all" { return true; }
    let Some(rest) = p.strip_prefix("core+") else { return false; };
    let names: Vec<&str> = rest.split(',').map(str::trim).collect();
    !names.is_empty() && names.iter().all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}
pub fn tool_pack_allows_extra(pack: &str, name: &str) -> bool {
    let p = pack.trim();
    p == "all" || p.strip_prefix("core+").map(|rest| rest.split(',').any(|n| n.trim() == name)).unwrap_or(false)
}

pub fn validate_config(cfg: &Config) -> Result<()> {
    let mut errors = Vec::new();
    if !MODES.contains(&cfg.mode.as_str()) { errors.push(format!("mode must be plan|suggest|auto-edit|full-auto (got {})", cfg.mode)); }
    if !valid_tool_pack(&cfg.tool_pack) { errors.push(format!("toolPack must be core|all|core+<tool>[,<tool>...] (got {})", cfg.tool_pack)); }
    for (name, v) in [("compactAt", cfg.context.compact_at), ("criticalAt", cfg.context.critical_at), ("target", cfg.context.target), ("deferGrowth", cfg.context.defer_growth), ("preserveRecentRatio", cfg.context.preserve_recent_ratio), ("foldBudgetRatio", cfg.context.fold_budget_ratio)] {
        if !v.is_finite() || v <= 0.0 || v >= 1.0 { errors.push(format!("context.{name} must be between 0 and 1")); }
    }
    if cfg.context.compact_at_tokens > 20_000_000 { errors.push("context.compactAtTokens must be <= 20000000 (or 0 to use compactAt ratio)".into()); }
    if cfg.context.critical_at <= cfg.context.compact_at { errors.push("context.criticalAt must be greater than context.compactAt".into()); }
    if cfg.context.target >= cfg.context.compact_at { errors.push("context.target must be lower than context.compactAt".into()); }
    if !cfg.provider.is_empty() && !cfg.providers.contains_key(&cfg.provider) { errors.push(format!("provider \"{}\" is not a configured connection", cfg.provider)); }
    if !errors.is_empty() { return Err(HarDeepError::with_code(format!("Invalid configuration: {}", errors.join("; ")), "CONFIG", 2)); }
    Ok(())
}

pub fn load_raw_user_config(home: &Path) -> Result<Value> {
    Ok(read_json_file(&home_paths(home).config)?.unwrap_or_else(|| json!({})))
}

pub fn sanitize_project_config(raw: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(theme) = raw.get("theme").and_then(Value::as_str) {
        if !theme.is_empty() && theme.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') { out.insert("theme".into(), json!(theme)); }
    }
    if let Some(tp) = raw.get("toolPack").and_then(Value::as_str) {
        if valid_tool_pack(tp) { out.insert("toolPack".into(), json!(tp.trim())); }
    }
    out
}

pub fn load_config(home: &Path, cwd: &Path, trusted: bool) -> Result<Config> {
    let user = load_raw_user_config(home)?;
    let mut merged = user.clone();
    if trusted {
        if let Some(p) = read_json_file(&project_paths(cwd).config)? {
            let safe = sanitize_project_config(&p);
            if !safe.is_empty() {
                deep_merge(&mut merged, &Value::Object(safe));
            }
        }
    }
    let cfg = normalize_config(&merged);
    validate_config(&cfg)?;
    Ok(cfg)
}

pub fn save_config(cfg: &Config, home: &Path) -> Result<Config> {
    ensure_home(home)?;
    let value = serde_json::to_value(cfg).unwrap();
    let normalized = normalize_config(&value);
    validate_config(&normalized)?;
    atomic_write(&home_paths(home).config, format!("{}\n", json_pretty(&serde_json::to_value(&normalized).unwrap())).as_bytes(), 0o600)?;
    Ok(normalized)
}

pub fn get_config_value<'a>(cfg: &'a Value, dotted: &str) -> Option<&'a Value> {
    let mut cur = cfg;
    for part in dotted.split('.').filter(|p| !p.is_empty()) {
        cur = cur.get(part)?;
    }
    Some(cur)
}
pub fn set_config_value(cfg: &mut Value, dotted: &str, value: Value) -> Result<Config> {
    let parts: Vec<&str> = dotted.split('.').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() { return Err(HarDeepError::with_code("Config key is required", "CONFIG", 2)); }
    if parts.iter().any(|p| matches!(*p, "__proto__" | "prototype" | "constructor")) { return Err(HarDeepError::with_code("Unsafe config key", "CONFIG", 2)); }
    let raw_schema = cfg.get("schema").and_then(Value::as_u64).unwrap_or(1);
    if raw_schema < CONFIG_SCHEMA as u64 {
        if raw_schema < 2 && cfg.get("toolPack").and_then(Value::as_str).map(|p| p.trim() == "core").unwrap_or(false) { cfg["toolPack"] = json!("all"); }
        if raw_schema < 3 && cfg.pointer("/exec/maxSteps").and_then(Value::as_u64) == Some(48) { cfg["exec"]["maxSteps"] = json!(0); }
        cfg["schema"] = json!(CONFIG_SCHEMA);
    }
    let mut cur: &mut Value = &mut *cfg;
    for part in &parts[..parts.len() - 1] {
        if !cur.get(*part).map(Value::is_object).unwrap_or(false) { cur[*part] = json!({}); }
        cur = cur.get_mut(*part).unwrap();
    }
    cur[parts[parts.len() - 1]] = value;
    let normalized = normalize_config(cfg);
    validate_config(&normalized)?;
    Ok(normalized)
}
pub fn parse_config_value(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| json!(text))
}

pub fn read_auth(home: &Path) -> Result<Value> {
    let raw = read_json_file(&home_paths(home).auth)?.unwrap_or_else(|| json!({}));
    let mut v = if raw.is_object() { raw } else { json!({}) };
    if !v.get("providers").map(Value::is_object).unwrap_or(false) { v["providers"] = json!({}); }
    Ok(v)
}
pub fn write_auth(auth: &Value, home: &Path) -> Result<()> {
    ensure_home(home)?;
    atomic_write(&home_paths(home).auth, format!("{}\n", json_pretty(auth)).as_bytes(), 0o600)
}
pub fn set_provider_key(provider_id: &str, api_key: &str, home: &Path) -> Result<()> {
    let mut auth = read_auth(home)?;
    if !auth["providers"][provider_id].is_object() { auth["providers"][provider_id] = json!({}); }
    auth["providers"][provider_id]["apiKey"] = json!(api_key);
    write_auth(&auth, home)
}
pub fn remove_provider_key(provider_id: &str, home: &Path) -> Result<()> {
    let mut auth = read_auth(home)?;
    if let Some(p) = auth["providers"].get_mut(provider_id).and_then(Value::as_object_mut) {
        p.remove("apiKey");
        if p.is_empty() { auth["providers"].as_object_mut().unwrap().remove(provider_id); }
    }
    write_auth(&auth, home)
}
pub fn resolve_api_key_static(provider_id: &str, cfg: &Config, home: &Path) -> String {
    let mut env = std::env::vars().collect::<BTreeMap<_, _>>();
    resolve_api_key_with_env(provider_id, cfg, home, &env)
}
pub fn resolve_api_key_with_env(provider_id: &str, cfg: &Config, home: &Path, env: &BTreeMap<String, String>) -> String {
    let p = cfg.providers.get(provider_id);
    let kind = p.map(|p| p.kind.as_str()).unwrap_or("auto");
    let generic = format!("HARDEEP_{}_API_KEY", provider_id.to_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>());
    let kind_env = p.and_then(|p| p.api_key_env.clone()).unwrap_or_else(|| provider_kind_key_env(kind).to_string());
    if let Some(v) = env.get(&generic) { if !v.is_empty() { return v.clone(); } }
    if let Some(v) = env.get(&kind_env) { if !v.is_empty() { return v.clone(); } }
    if p.and_then(|p| p.use_generic_key_env).unwrap_or(false) {
        if let Some(v) = env.get("HARDEEP_API_KEY") { if !v.is_empty() { return v.clone(); } }
    }
    let _ = env;
    read_auth(home).ok().and_then(|a| a["providers"][provider_id]["apiKey"].as_str().map(|s| s.to_string())).unwrap_or_default()
}
pub fn mask_secret(secret: &str) -> String {
    if secret.is_empty() { return "(not set)".into(); }
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 8 { return format!("{}…{} ({} chars)", chars[0], chars[chars.len() - 1], chars.len()); }
    format!("{}…{} ({} chars)", chars[..4].iter().collect::<String>(), chars[chars.len() - 4..].iter().collect::<String>(), chars.len())
}

// ── trust ───────────────────────────────────────────────────────────────
pub fn read_trust(home: &Path) -> Result<Value> {
    let v = read_json_file(&home_paths(home).trust)?.unwrap_or_else(|| json!({"workspaces": {}}));
    if !v.get("workspaces").map(Value::is_object).unwrap_or(false) { return Ok(json!({"workspaces": {}})); }
    Ok(v)
}
pub fn is_trusted(cwd: &Path, home: &Path) -> Result<bool> {
    let data = read_trust(home)?;
    let real = real_or_normal(cwd).to_string_lossy().to_string();
    let raw = normalize_path(cwd).to_string_lossy().to_string();
    Ok(data["workspaces"].get(&real).is_some() || data["workspaces"].get(&raw).is_some())
}
pub fn trust_workspace(cwd: &Path, home: &Path) -> Result<String> {
    let mut data = read_trust(home)?;
    let real = real_or_normal(cwd).to_string_lossy().to_string();
    data["workspaces"][&real] = json!({"trustedAt": now_iso()});
    ensure_home(home)?;
    atomic_write(&home_paths(home).trust, format!("{}\n", json_pretty(&data)).as_bytes(), 0o600)?;
    Ok(real)
}
pub fn untrust_workspace(cwd: &Path, home: &Path) -> Result<String> {
    let mut data = read_trust(home)?;
    let real = real_or_normal(cwd).to_string_lossy().to_string();
    let raw = normalize_path(cwd).to_string_lossy().to_string();
    if let Some(ws) = data["workspaces"].as_object_mut() { ws.remove(&real); ws.remove(&raw); }
    ensure_home(home)?;
    atomic_write(&home_paths(home).trust, format!("{}\n", json_pretty(&data)).as_bytes(), 0o600)?;
    Ok(real)
}
pub fn read_project_instructions(cwd: &Path, trusted: bool) -> (String, Vec<String>) {
    if !trusted { return (String::new(), vec![]); }
    let mut chunks = Vec::new();
    let mut loaded = Vec::new();
    for name in ["HARDEEP.md", "AGENTS.md"] {
        if let Ok(raw) = fs::read_to_string(cwd.join(name)) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let cut: String = trimmed.chars().take(16000).collect();
                chunks.push(format!("<project_instructions file=\"{name}\">\n{cut}\n</project_instructions>"));
                loaded.push(name.to_string());
            }
        }
    }
    (chunks.join("\n\n"), loaded)
}

// ── models ──────────────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub provider: String,
    #[serde(rename = "contextWindow")] pub context_window: u64,
    #[serde(rename = "maxOutput")] pub max_output: u64,
    pub reasoning: bool,
    #[serde(rename = "supportsEffort")] pub supports_effort: bool,
    #[serde(rename = "defaultEffort")] pub default_effort: String,
    pub efforts: Vec<String>,
    pub note: String,
    #[serde(default)] pub vision: bool,
    #[serde(rename = "supportsThinkingToggle", default)] pub supports_thinking_toggle: bool,
    #[serde(rename = "thinkingDefault", default)] pub thinking_default: bool,
    #[serde(rename = "reasoningEcho", default = "d_reasoning_echo")] pub reasoning_echo: String,
    #[serde(rename = "supportsToolChoice", default = "d_true")] pub supports_tool_choice: bool,
    #[serde(rename = "supportsStrictTools", default)] pub supports_strict_tools: bool,
    #[serde(rename = "supportsServerTools", default)] pub supports_server_tools: bool,
    #[serde(rename = "supportsPrefixContinuation", default)] pub supports_prefix_continuation: bool,
    #[serde(default)] pub deprecated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub pricing: Option<ModelPricing>,
}
fn d_reasoning_echo() -> String { "current-turn".into() }
impl ModelInfo {
    pub fn to_json(&self) -> Value { serde_json::to_value(self).unwrap() }
}
pub fn infer_model_info(provider: &str, model_id: &str, cfg: Option<&Config>) -> ModelInfo {
    let clean = model_id.rsplit_once('/').map(|(_, m)| m).unwrap_or(model_id).to_string();
    let ds_v4 = |id: &str, label: &str, max_output: u64, vision: bool, note: &str, deprecated: bool| ModelInfo {
        id: id.into(), label: label.into(), provider: provider.into(), context_window: 1_000_000, max_output,
        reasoning: true, supports_effort: true, default_effort: "max".into(),
        efforts: vec!["low".into(), "high".into(), "max".into(), "off".into()],
        note: note.into(), vision,
        supports_thinking_toggle: true, thinking_default: true, reasoning_echo: "tool-request".into(),
        supports_tool_choice: true, supports_strict_tools: true, supports_server_tools: true,
        supports_prefix_continuation: true, deprecated, pricing: builtin_model_pricing(id),
    };
    let legacy = |id: &str, label: &str, max_output: u64, reasoning: bool, efforts: Vec<&str>, def: &str, note: &str, echo: &str| ModelInfo {
        id: id.into(), label: label.into(), provider: provider.into(), context_window: 131_072, max_output,
        reasoning, supports_effort: false, default_effort: def.into(),
        efforts: efforts.into_iter().map(String::from).collect(), note: note.into(), vision: false,
        supports_thinking_toggle: false, thinking_default: reasoning, reasoning_echo: echo.into(),
        supports_tool_choice: true, supports_strict_tools: false, supports_server_tools: false,
        supports_prefix_continuation: false, deprecated: true, pricing: builtin_model_pricing(id),
    };
    let mut info = match clean.as_str() {
        "deepseek-flash" => ds_v4(&clean, "DeepSeek Flash", 384_000, true, "DeepSeek V4.1 Flash with native web search, URL reading and thinking toggle", false),
        "deepseek-v4.1-flash" => ds_v4(&clean, "DeepSeek V4.1 Flash", 384_000, true, "DeepSeek V4.1 Flash with native web tools and thinking toggle", false),
        "deepseek-v4-pro" => ds_v4(&clean, "DeepSeek V4 Pro", 384_000, false, "DeepSeek V4 Pro for the hardest tasks", false),
        "deepseek-chat" => legacy(&clean, "DeepSeek Chat", 8_192, false, vec!["off"], "off", "Legacy non-thinking alias; prefer deepseek-flash", "never"),
        "deepseek-reasoner" => legacy(&clean, "DeepSeek Reasoner", 65_536, true, vec!["high"], "high", "Legacy thinking alias; prefer deepseek-flash or deepseek-v4-pro", "never"),
        "claude-sonnet-4-5" => ModelInfo {
            id: clean.clone(), label: "Claude Sonnet 4.5".into(), provider: provider.into(), context_window: 200_000, max_output: 64_000,
            reasoning: true, supports_effort: false, default_effort: "high".into(), efforts: vec!["low".into(), "high".into()],
            note: "Anthropic Claude model".into(), vision: true, supports_thinking_toggle: false, thinking_default: true,
            reasoning_echo: "current-turn".into(), supports_tool_choice: true, supports_strict_tools: false,
            supports_server_tools: false, supports_prefix_continuation: false, deprecated: false, pricing: builtin_model_pricing(&clean),
        },
        "gemini-2.5-pro" | "gemini-2.5-flash" => {
            let flash = clean.ends_with("flash");
            ModelInfo {
                id: clean.clone(), label: if flash { "Gemini 2.5 Flash" } else { "Gemini 2.5 Pro" }.into(), provider: provider.into(),
                context_window: 1_048_576, max_output: 65_536, reasoning: true, supports_effort: false, default_effort: "high".into(),
                efforts: vec!["low".into(), "high".into()], note: "Google Gemini 2.5 model".into(), vision: true,
                supports_thinking_toggle: false, thinking_default: true, reasoning_echo: "current-turn".into(),
                supports_tool_choice: true, supports_strict_tools: false, supports_server_tools: false,
                supports_prefix_continuation: false, deprecated: false, pricing: builtin_model_pricing(&clean),
            }
        }
        _ => {
            let lower = clean.to_lowercase();
            let is_ds = lower.contains("deepseek");
            let looks_v4 = is_ds && (lower.contains("v4") || lower.contains("flash"));
            let is_claude = lower.contains("claude"); let is_gemini = lower.contains("gemini");
            if looks_v4 {
                ds_v4(&clean, &clean, 384_000, lower.contains("flash") && !lower.contains("pro"), "Unlisted DeepSeek V4-class model: using DeepSeek V4 capabilities; override in config if needed", false)
            } else {
                let reasoning = if is_ds { !lower.contains("chat") } else { is_claude || is_gemini };
                let cw = if is_claude { 200_000 } else if is_gemini { 1_048_576 } else if is_ds { 1_000_000 } else { 131_072 };
                let mo = if is_claude { 64_000 } else if is_gemini { 65_536 } else if is_ds { 384_000 } else { 16_384 };
                let supports = is_ds && lower.contains("pro");
                let efforts = if reasoning { if supports { vec!["low", "high", "max", "off"] } else { vec!["high"] } } else { vec!["off"] };
                let def = if reasoning { if supports { "max" } else { "high" } } else { "off" };
                ModelInfo {
                    id: clean.clone(), label: clean.clone(), provider: provider.into(), context_window: cw, max_output: mo,
                    reasoning, supports_effort: supports, default_effort: def.into(), efforts: efforts.into_iter().map(String::from).collect(),
                    note: "Unlisted model: using conservative defaults; override contextWindow or capabilities in config if needed".into(),
                    vision: false, supports_thinking_toggle: false, thinking_default: reasoning,
                    reasoning_echo: if is_ds && !lower.contains("chat") { "tool-request".into() } else { "current-turn".into() },
                    supports_tool_choice: true, supports_strict_tools: false, supports_server_tools: false,
                    supports_prefix_continuation: false, deprecated: false, pricing: builtin_model_pricing(&clean),
                }
            }
        }
    };
    if let Some(cfg) = cfg {
        let mut layers: Vec<Value> = Vec::new();
        if let Some(v) = cfg.providers.get(provider).and_then(|p| p.model_meta.get(&clean)) { layers.push(v.clone()); }
        if let Some(v) = cfg.models.get(&clean) { layers.push(v.clone()); }
        if let Some(v) = cfg.extra.get("modelOverrides").and_then(|m| m.get(&clean)) { layers.push(v.clone()); }
        for layer in layers {
            if let Some(v) = layer.get("contextWindow").and_then(Value::as_u64) { if v > 0 { info.context_window = v; } }
            if let Some(v) = layer.get("maxOutput").and_then(Value::as_u64) { if v > 0 { info.max_output = v; } }
            if let Some(v) = layer.get("reasoning").and_then(Value::as_bool) { info.reasoning = v; }
            if let Some(v) = layer.get("supportsEffort").and_then(Value::as_bool) { info.supports_effort = v; }
            if let Some(v) = layer.get("defaultEffort").and_then(Value::as_str) { info.default_effort = v.into(); }
            if let Some(arr) = layer.get("efforts").and_then(Value::as_array) { if !arr.is_empty() { info.efforts = arr.iter().filter_map(Value::as_str).map(String::from).collect(); } }
            if let Some(v) = layer.get("label").and_then(Value::as_str) { info.label = v.into(); }
            if let Some(v) = layer.get("vision").and_then(Value::as_bool) { info.vision = v; }
            if let Some(v) = layer.get("supportsThinkingToggle").and_then(Value::as_bool) { info.supports_thinking_toggle = v; }
            if let Some(v) = layer.get("thinkingDefault").and_then(Value::as_bool) { info.thinking_default = v; }
            if let Some(v) = layer.get("reasoningEcho").and_then(Value::as_str) { info.reasoning_echo = v.to_string(); }
            if let Some(v) = layer.get("supportsToolChoice").and_then(Value::as_bool) { info.supports_tool_choice = v; }
            if let Some(v) = layer.get("supportsStrictTools").and_then(Value::as_bool) { info.supports_strict_tools = v; }
            if let Some(v) = layer.get("supportsServerTools").and_then(Value::as_bool) { info.supports_server_tools = v; }
            if let Some(v) = layer.get("supportsPrefixContinuation").and_then(Value::as_bool) { info.supports_prefix_continuation = v; }
            if let Some(v) = layer.get("deprecated").and_then(Value::as_bool) { info.deprecated = v; }
            if let Some(v) = layer.get("pricing").and_then(|p| serde_json::from_value::<ModelPricing>(p.clone()).ok()) { info.pricing = Some(v); }
        }
        if let Some(p) = cfg.pricing.models.get(&clean).or_else(|| cfg.pricing.models.get(model_id)) { info.pricing = Some(p.clone()); }
    }
    if !info.reasoning { info.default_effort = "off".into(); }
    if !info.efforts.contains(&info.default_effort) { info.default_effort = info.efforts.last().cloned().unwrap_or_else(|| "off".into()); }
    info
}

#[derive(Debug, Clone)]
pub struct Selection {
    pub provider: String,
    pub provider_kind: String,
    pub base_url: String,
    pub model: String,
    pub effort: String,
    pub info: ModelInfo,
}
impl Selection {
    pub fn to_json(&self) -> Value {
        json!({"provider": self.provider, "providerKind": self.provider_kind, "baseUrl": self.base_url, "model": self.model, "effort": self.effort, "info": self.info.to_json()})
    }
}
pub fn resolve_selection(cfg: &Config, provider_override: Option<&str>, model_override: Option<&str>, effort_override: Option<&str>, base_url_override: Option<&str>) -> Option<Selection> {
    let mut provider_id = provider_override.filter(|s| !s.is_empty()).unwrap_or(&cfg.provider).to_string();
    let mut requested = model_override.filter(|s| !s.is_empty()).unwrap_or(&cfg.model).to_string();
    if let Some((maybe_provider, rest)) = requested.split_once('/') {
        if cfg.providers.contains_key(maybe_provider) { provider_id = maybe_provider.to_string(); requested = rest.to_string(); }
    }
    let pc = cfg.providers.get(&provider_id)?;
    if requested.is_empty() { requested = pc.models.first().cloned().unwrap_or_default(); }
    if requested.is_empty() { return None; }
    let base_url = base_url_override.filter(|s| !s.is_empty()).unwrap_or(&pc.base_url).trim_end_matches('/').to_string();
    let info = infer_model_info(&provider_id, &requested, Some(cfg));
    let configured_effort = if provider_id == cfg.provider && requested == cfg.model { Some(cfg.reasoning_effort.as_str()) } else { None };
    let raw_effort = effort_override.filter(|s| !s.is_empty()).or(configured_effort).unwrap_or(&info.default_effort);
    let effort = if !info.reasoning { "off".into() } else if info.efforts.iter().any(|e| e == raw_effort) { raw_effort.to_string() } else { info.default_effort.clone() };
    Some(Selection { provider: provider_id, provider_kind: if pc.kind.is_empty() { "auto".into() } else { pc.kind.clone() }, base_url, model: requested, effort, info })
}

pub fn enabled_model_entries(cfg: &Config) -> Vec<(String, String, ModelInfo)> {
    let mut out = Vec::new();
    for (pid, p) in &cfg.providers {
        if !p.enabled { continue; }
        for id in &p.models {
            if id.contains('/') { continue; }
            out.push((pid.clone(), id.clone(), infer_model_info(pid, id, Some(cfg))));
        }
    }
    out
}
pub fn derive_provider_id(base_url: &str, kind: &str, existing: &BTreeMap<String, ProviderConfig>) -> String {
    let host = url::Url::parse(base_url).ok().and_then(|u| u.host_str().map(|h| h.to_string())).unwrap_or_default();
    let host = host.trim_start_matches("www.").trim_start_matches("api.").to_string();
    let mut raw;
    if !kind.is_empty() && kind != "auto" && kind != "openai-compatible" { raw = kind.to_string(); }
    else {
        let first = host.split('.').next().unwrap_or("");
        raw = if first.is_empty() || first == "localhost" || first.chars().all(|c| c.is_ascii_digit()) {
            if kind == "auto" { "provider".into() } else { kind.into() }
        } else { first.into() };
    }
    raw = raw.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    if raw.is_empty() { raw = "provider".into(); }
    let base: String = raw.chars().take(24).collect();
    if !existing.contains_key(&base) { return base; }
    for n in 2..1000 { let c = format!("{base}{n}"); if !existing.contains_key(&c) { return c; } }
    format!("{}{}", base, now_secs() % 1000)
}

pub fn validate_json_keys(v: &Value) -> HashSet<String> {
    v.as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default()
}
