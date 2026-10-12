use crate::commands::TuiLaunchOptions;
use crate::context::*;
use crate::core::*;
use crate::host::*;
use crate::provider::*;
use crate::runtime::*;
use crate::tools::*;
use crate::update::UpdateInfo;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use crossterm::terminal;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex as AsyncMutex};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

// ── theme ───────────────────────────────────────────────────────────────
#[derive(Clone, Debug)]
pub struct Theme {
    pub label: String,
    pub bg: String, pub panel: String, pub panel_alt: String, pub overlay_bg: String, pub tool_bg: String, pub tool_header_bg: String,
    pub border: String, pub border_strong: String, pub border_focus: String,
    pub text: String, pub text_strong: String, pub muted: String, pub faint: String,
    pub accent: String, pub accent2: String, pub accent_dim: String, pub amber: String, pub gold: String,
    pub green: String, pub red: String, pub purple: String, pub cyan: String,
    pub user_bg: String, pub user_label: String, pub assistant_label: String,
    pub code_bg: String, pub code_text: String, pub selection_bg: String, pub selection_fg: String,
    pub shadow: String, pub warning_bg: String, pub warning_text: String, pub error_bg: String, pub error_text: String,
    pub pill_bg: String, pub pill_text: String, pub ctx_bar_empty: String, pub stat_box_bg: String, pub stat_box_border: String,
}
impl Theme {
    fn base(label: &str) -> Self {
        Self {
            label: label.into(),
            bg: "#080a10".into(), panel: "#111521".into(), panel_alt: "#151a28".into(), overlay_bg: "#111521".into(), tool_bg: "#0c0f17".into(), tool_header_bg: "#151a28".into(),
            border: "#1e3345".into(), border_strong: "#2c5170".into(), border_focus: "#ff8c42".into(),
            text: "#e6f2fb".into(), text_strong: "#ffffff".into(), muted: "#8aa6bd".into(), faint: "#587389".into(),
            accent: "#ff8c42".into(), accent2: "#ffb37a".into(), accent_dim: "#1d9d8b".into(), amber: "#ffd27a".into(), gold: "#9ed8ff".into(),
            green: "#5ef0b0".into(), red: "#ff6b7a".into(), purple: "#a99aff".into(), cyan: "#45d8e8".into(),
            user_bg: "#1b1410".into(), user_label: "#ffb37a".into(), assistant_label: "#ff8c42".into(),
