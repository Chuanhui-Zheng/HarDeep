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
use std::cell::{Cell as StdCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex as AsyncMutex};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

// ── theme ───────────────────────────────────────────────────────────────
pub const INPUT_BLINK_MS: u64 = 530;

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
            bg: "#05080d".into(), panel: "#0a111a".into(), panel_alt: "#0f1a27".into(), overlay_bg: "#0b131d".into(), tool_bg: "#070d14".into(), tool_header_bg: "#0d1723".into(),
            border: "#1e3345".into(), border_strong: "#2c5170".into(), border_focus: "#3ce6c4".into(),
            text: "#e6f2fb".into(), text_strong: "#ffffff".into(), muted: "#8aa6bd".into(), faint: "#587389".into(),
            accent: "#3ce6c4".into(), accent2: "#5aa9ff".into(), accent_dim: "#1d9d8b".into(), amber: "#ffd27a".into(), gold: "#9ed8ff".into(),
            green: "#5ef0b0".into(), red: "#ff6b7a".into(), purple: "#a99aff".into(), cyan: "#45d8e8".into(),
            user_bg: "#0d2238".into(), user_label: "#7bc4ff".into(), assistant_label: "#3ce6c4".into(),
            code_bg: "#081019".into(), code_text: "#cfe7f5".into(), selection_bg: "#15485c".into(), selection_fg: "#f2fdff".into(),
            shadow: "#000000".into(), warning_bg: "#2a2415".into(), warning_text: "#ffd27a".into(), error_bg: "#2b141a".into(), error_text: "#ffb3bd".into(),
            pill_bg: "#102433".into(), pill_text: "#bfe3ff".into(), ctx_bar_empty: "#3a4555".into(), stat_box_bg: "#111923".into(), stat_box_border: "#8892a6".into(),
        }
    }
    pub fn from_override(&self, palette: &BTreeMap<String, String>) -> Self {
        let mut t = self.clone();
        let set = |field: &mut String, key: &str| { if let Some(v) = palette.get(key) { if v.len() == 7 && v.starts_with('#') { *field = v.clone(); } } };
        set(&mut t.bg, "bg"); set(&mut t.panel, "panel"); set(&mut t.panel_alt, "panelAlt"); set(&mut t.overlay_bg, "overlayBg"); set(&mut t.tool_bg, "toolBg"); set(&mut t.tool_header_bg, "toolHeaderBg");
        set(&mut t.border, "border"); set(&mut t.border_strong, "borderStrong"); set(&mut t.border_focus, "borderFocus");
        set(&mut t.text, "text"); set(&mut t.text_strong, "textStrong"); set(&mut t.muted, "muted"); set(&mut t.faint, "faint");
        set(&mut t.accent, "accent"); set(&mut t.accent2, "accent2"); set(&mut t.accent_dim, "accentDim"); set(&mut t.amber, "amber"); set(&mut t.gold, "gold");
        set(&mut t.green, "green"); set(&mut t.red, "red"); set(&mut t.purple, "purple"); set(&mut t.cyan, "cyan");
        set(&mut t.user_bg, "userBg"); set(&mut t.user_label, "userLabel"); set(&mut t.assistant_label, "assistantLabel");
        set(&mut t.code_bg, "codeBg"); set(&mut t.code_text, "codeText"); set(&mut t.selection_bg, "selectionBg"); set(&mut t.selection_fg, "selectionFg");
        set(&mut t.warning_bg, "warningBg"); set(&mut t.warning_text, "warningText"); set(&mut t.error_bg, "errorBg"); set(&mut t.error_text, "errorText");
        t
    }
}
pub fn builtin_themes() -> BTreeMap<String, Theme> {
    let mut map = BTreeMap::new();
    map.insert("abyss".into(), Theme::base("Abyss"));
    let mut dawn = Theme::base("Dawn");
    dawn.bg = "#f5efe4".into(); dawn.panel = "#fffaf1".into(); dawn.panel_alt = "#efe4d1".into(); dawn.overlay_bg = "#fffaf1".into(); dawn.tool_bg = "#f1e9db".into(); dawn.tool_header_bg = "#e9dcc7".into();
    dawn.border = "#d5c2a4".into(); dawn.border_strong = "#b89f7c".into(); dawn.border_focus = "#0f8b8d".into(); dawn.text = "#243340".into(); dawn.text_strong = "#111b24".into(); dawn.muted = "#69737f".into(); dawn.faint = "#9b9182".into();
    dawn.accent = "#0f8b8d".into(); dawn.accent2 = "#0b6f74".into(); dawn.accent_dim = "#5fa8a5".into(); dawn.amber = "#c66a1f".into(); dawn.gold = "#a87815".into(); dawn.green = "#257a50".into(); dawn.red = "#bf3f33".into();
    dawn.user_bg = "#f2e2c7".into(); dawn.user_label = "#b35a12".into(); dawn.assistant_label = "#0f7f82".into(); dawn.code_bg = "#efe6d6".into(); dawn.code_text = "#263f4d".into(); dawn.selection_bg = "#f3d6a8".into(); dawn.selection_fg = "#1b2832".into();
    dawn.warning_bg = "#faedc9".into(); dawn.warning_text = "#7a4e08".into(); dawn.error_bg = "#f8dcd6".into(); dawn.error_text = "#8d2a20".into(); dawn.stat_box_bg = "#efe7d9".into(); dawn.stat_box_border = "#b8a98f".into(); dawn.ctx_bar_empty = "#c7bca8".into();
    map.insert("dawn".into(), dawn);
    let mut kelp = Theme::base("Kelp");
    kelp.bg = "#061513".into(); kelp.panel = "#0a211d".into(); kelp.panel_alt = "#0f3029".into(); kelp.overlay_bg = "#0a211d".into(); kelp.tool_bg = "#08201b".into(); kelp.tool_header_bg = "#0d2a24".into(); kelp.border = "#1d463d".into(); kelp.border_strong = "#2c6557".into(); kelp.border_focus = "#7fe3c0".into();
    kelp.text = "#dbeee6".into(); kelp.muted = "#84a89b".into(); kelp.faint = "#53786d".into(); kelp.accent = "#7fe3c0".into(); kelp.accent2 = "#39b79c".into(); kelp.green = "#a5e87f".into(); kelp.cyan = "#70d8e8".into(); kelp.user_bg = "#0f2d27".into(); kelp.user_label = "#f2c078".into(); kelp.assistant_label = "#7fe3c0".into();
    map.insert("kelp".into(), kelp);
    let mut mono = Theme::base("Mono");
    mono.bg = "#0c0d10".into(); mono.panel = "#15171c".into(); mono.panel_alt = "#1c1f26".into(); mono.overlay_bg = "#15171c".into(); mono.tool_bg = "#13151a".into(); mono.tool_header_bg = "#1a1d23".into(); mono.border = "#343842".into(); mono.border_strong = "#505663".into(); mono.border_focus = "#e8b866".into(); mono.accent = "#e8b866".into(); mono.accent2 = "#c99a4e".into(); mono.user_bg = "#1b1d22".into(); mono.user_label = "#e8b866".into(); mono.assistant_label = "#f2f2f2".into();
    map.insert("mono".into(), mono);
    map
}
pub fn resolve_color_mode(env: &BTreeMap<String, String>) -> String {
    if let Some(v) = env.get("HARDEEP_COLOR").map(|s| s.to_lowercase()) {
        if ["truecolor", "24bit", "true"].contains(&v.as_str()) { return "truecolor".into(); }
        if v == "256" { return "256".into(); }
        if v == "16" { return "16".into(); }
        if v == "none" || v == "0" { return "none".into(); }
    }
    let ct = env.get("COLORTERM").map(|s| s.to_lowercase()).unwrap_or_default();
    if ct.contains("truecolor") || ct.contains("24bit") { return "truecolor".into(); }
    let term = env.get("TERM").map(|s| s.to_lowercase()).unwrap_or_default();
    if term.contains("256") || term.contains("kitty") || term.contains("wezterm") || term.contains("ghostty") { return "256".into(); }
    // A full-screen TUI always needs explicit theme backgrounds. NO_COLOR and
    // dumb terminals otherwise render the whole launch/home screen in the
    // terminal's default white; only HARDEEP_COLOR=none disables color now.
    "256".into()
}

pub fn deepseek_models(models: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = models.into_iter().filter(|m| m.to_lowercase().contains("deepseek")).collect();
    out.sort_by_key(|m| m.to_lowercase());
    let mut dedup = Vec::new();
    for m in out { if !dedup.iter().any(|x: &String| x.eq_ignore_ascii_case(&m)) { dedup.push(m); } }
    dedup
}

// ── screen buffer ───────────────────────────────────────────────────────
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style { pub fg: Option<String>, pub bg: Option<String>, pub bold: bool, pub dim: bool, pub italic: bool, pub underline: bool, pub inverse: bool }
impl Style {
    pub fn new() -> Self { Self::default() }
    pub fn fg(mut self, c: &str) -> Self { self.fg = Some(c.into()); self }
    pub fn bg(mut self, c: &str) -> Self { self.bg = Some(c.into()); self }
    pub fn bold(mut self) -> Self { self.bold = true; self }
    pub fn dim(mut self) -> Self { self.dim = true; self }
    pub fn italic(mut self) -> Self { self.italic = true; self }
    pub fn underline(mut self) -> Self { self.underline = true; self }
    pub fn inverse(mut self) -> Self { self.inverse = true; self }
}
pub fn parse_hex(hex: &str) -> (u8, u8, u8) {
    let v = hex.trim().trim_start_matches('#');
    let full = if v.len() == 3 { v.chars().flat_map(|c| [c, c]).collect::<String>() } else { format!("{:0<6}", v).chars().take(6).collect() };
    let n = u32::from_str_radix(&full, 16).unwrap_or(0);
    (((n >> 16) & 255) as u8, ((n >> 8) & 255) as u8, (n & 255) as u8)
}
fn rgb_to_256(r: u8, g: u8, b: u8) -> u8 {
    let levels = [0u8, 95, 135, 175, 215, 255];
    let mut best = (u8::MAX, 0i32, f64::MAX);
    for (ri, rv) in levels.iter().enumerate() { for (gi, gv) in levels.iter().enumerate() { for (bi, bv) in levels.iter().enumerate() {
        let d = 0.3 * (*rv as f64 - r as f64).powi(2) + 0.59 * (*gv as f64 - g as f64).powi(2) + 0.11 * (*bv as f64 - b as f64).powi(2);
        if d < best.2 { best = (16 + (36 * ri + 6 * gi + bi) as u8, 0, d); }
    } } }
    for i in 0..24 { let v = 8 + i * 10; let d = 0.3 * (v as f64 - r as f64).powi(2) + 0.59 * (v as f64 - g as f64).powi(2) + 0.11 * (v as f64 - b as f64).powi(2); if d < best.2 { best = (232 + i as u8, 0, d); } }
    best.0
}
const ANSI16: [(u8,u8,u8); 16] = [(0,0,0),(128,0,0),(0,128,0),(128,128,0),(0,0,128),(128,0,128),(0,128,128),(192,192,192),(128,128,128),(255,0,0),(0,255,0),(255,255,0),(0,0,255),(255,0,255),(0,255,255),(255,255,255)];
fn rgb_to_16(r: u8, g: u8, b: u8, bg: bool) -> String {
    let mut best = (0usize, f64::MAX);
    for (i, p) in ANSI16.iter().enumerate() { let d = 0.3 * (r as f64 - p.0 as f64).powi(2) + 0.59 * (g as f64 - p.1 as f64).powi(2) + 0.11 * (b as f64 - p.2 as f64).powi(2); if d < best.1 { best = (i, d); } }
    let code = if best.0 < 8 { if bg { 40 + best.0 } else { 30 + best.0 } } else { if bg { 100 + (best.0 - 8) } else { 90 + (best.0 - 8) } };
    code.to_string()
}
pub fn sgr_style(style: &Style, mode: &str) -> String {
    let mut parts = Vec::new();
    if style.bold { parts.push("1".into()); }
    if style.dim { parts.push("2".into()); }
    if style.italic { parts.push("3".into()); }
    if style.underline { parts.push("4".into()); }
    if style.inverse { parts.push("7".into()); }
    if mode == "none" { return parts.join(";"); }
    let color = |hex: &str, is_bg: bool| -> Option<String> {
        if hex.is_empty() { return None; }
        if mode == "truecolor" { let (r, g, b) = parse_hex(hex); Some(format!("{};2;{};{};{}", if is_bg { 48 } else { 38 }, r, g, b)) }
        else if mode == "256" { let (r, g, b) = parse_hex(hex); Some(format!("{};5;{}", if is_bg { 48 } else { 38 }, rgb_to_256(r, g, b))) }
        else { let (r, g, b) = parse_hex(hex); Some(rgb_to_16(r, g, b, is_bg)) }
    };
    if let Some(f) = style.fg.as_deref().and_then(|h| color(h, false)) { parts.push(f); }
    if let Some(b) = style.bg.as_deref().and_then(|h| color(h, true)) { parts.push(b); }
    parts.join(";")
}

#[derive(Clone, Debug)]
struct Cell { ch: String, style: Style, skip: bool }
impl Default for Cell { fn default() -> Self { Self { ch: " ".into(), style: Style::default(), skip: false } } }

pub struct Screen { pub width: usize, pub height: usize, cells: Vec<Cell>, pub theme: Theme, pub cursor: Option<(usize, usize)>, pub cursor_anchor: Option<(usize, usize)> }
impl Screen {
    pub fn new(width: usize, height: usize, theme: &Theme) -> Self {
        let mut s = Self { width, height, cells: vec![Cell::default(); width * height], theme: theme.clone(), cursor: None, cursor_anchor: None };
        s.fill(Style::new().bg(&theme.bg).fg(&theme.text));
        s
    }
    fn idx(&self, x: usize, y: usize) -> Option<usize> { if x < self.width && y < self.height { Some(y * self.width + x) } else { None } }
    pub fn fill(&mut self, style: Style) { for c in &mut self.cells { c.ch = " ".into(); c.style = style.clone(); c.skip = false; } }
    pub fn fill_rect(&mut self, x: usize, y: usize, w: usize, h: usize, style: Style) {
        if w == 0 || h == 0 { return; }
        let right = x.saturating_add(w);
        for yy in y..(y + h).min(self.height) {
            // Clear orphaned halves of wide glyphs straddling either edge;
            // otherwise a CJK char outside the rect can shift the entire row.
            if x > 0 {
                if let Some(i) = self.idx(x - 1, yy) {
                    if self.cells[i].ch.width() == 2 {
                        let old = self.cells[i].style.clone();
                        self.cells[i] = Cell { ch: " ".into(), style: old, skip: false };
                    }
                }
            }
            for xx in x..right.min(self.width) {
                if let Some(i) = self.idx(xx, yy) { self.cells[i] = Cell { ch: " ".into(), style: style.clone(), skip: false }; }
            }
            if right < self.width {
                if let Some(i) = self.idx(right, yy) {
                    if self.cells[i].skip {
                        let old = self.cells[i].style.clone();
                        self.cells[i] = Cell { ch: " ".into(), style: old, skip: false };
                    }
                }
            }
        }
    }
    pub fn dim_backdrop(&mut self) {
        if self.width * self.height > 4_000_000 { return; }
        let (br, bg, bb) = parse_hex(&self.theme.bg);
        let (fr, fg, fb) = parse_hex(&self.theme.faint);
        let mix = |a: u8, b: u8| ((a as u16 * 3 + b as u16 * 2) / 5) as u8;
        let dim_fg = format!("#{:02x}{:02x}{:02x}", mix(br, fr), mix(bg, fg), mix(bb, fb));
        let base_bg = self.theme.bg.clone();
        for c in &mut self.cells {
            let visible = !c.skip && c.ch != " ";
            c.style = Style { fg: if visible { Some(dim_fg.clone()) } else { None }, bg: Some(base_bg.clone()), bold: false, dim: false, italic: false, underline: false, inverse: false };
        }
    }
    fn clear_wide_overlap(&mut self, x: usize, y: usize) {
        if let Some(i) = self.idx(x, y) {
            if self.cells[i].skip { if x > 0 { if let Some(pi) = self.idx(x - 1, y) { if self.cells[pi].ch.width() == 2 { self.cells[pi].ch = " ".into(); self.cells[pi].skip = false; } } } }
            if self.cells[i].ch.width() == 2 && x + 1 < self.width { if let Some(ni) = self.idx(x + 1, y) { if self.cells[ni].skip { self.cells[ni].skip = false; self.cells[ni].ch = " ".into(); } } }
        }
    }
    pub fn write(&mut self, x: usize, y: usize, text: &str, style: Style, max_width: usize) -> usize {
        if y >= self.height { return x; }
        let mut cx = x;
        let limit = (x + max_width).min(self.width);
        for ch in text.chars() {
            if ch == '\n' { continue; }
            let w = ch.width().unwrap_or(0);
            if w == 0 { continue; }
            if cx + w > limit { break; }
            self.clear_wide_overlap(cx, y);
            let mut style = style.clone();
            if style.bg.is_none() {
                if let Some(i) = self.idx(cx, y) { style.bg = self.cells[i].style.bg.clone(); }
            }
            if let Some(i) = self.idx(cx, y) { self.cells[i] = Cell { ch: ch.to_string(), style: style.clone(), skip: false }; }
            if w == 2 { if let Some(i) = self.idx(cx + 1, y) { self.cells[i] = Cell { ch: String::new(), style, skip: true }; } }
            cx += w;
        }
        cx
    }
    pub fn draw_box(&mut self, x: usize, y: usize, w: usize, h: usize, border_style: Style, fill_style: Style, title: Option<&str>, title_style: Style) {
        if w < 2 || h < 2 { return; }
        self.fill_rect(x, y, w, h, fill_style);
        let top = "─".repeat(w.saturating_sub(2));
        self.write(x, y, &format!("╭{top}╮"), border_style.clone(), w);
        if h > 1 { self.write(x, y + h - 1, &format!("╰{top}╯"), border_style.clone(), w); }
        for row in y + 1..y + h - 1 { self.write(x, row, "│", border_style.clone(), 1); self.write(x + w - 1, row, "│", border_style.clone(), 1); }
        if let Some(t) = title { if w > 4 { self.write(x + 1, y, &format!(" {t} "), title_style, w - 2); } }
    }
    pub fn to_lines(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.height);
        for y in 0..self.height {
            let mut line = String::new();
            for x in 0..self.width { let c = &self.cells[y * self.width + x]; if !c.skip { line.push_str(&c.ch); } }
            out.push(line.trim_end().to_string());
        }
        out
    }
    pub fn to_ansi(&self, mode: &str) -> String {
        // Raw mode disables ONLCR, so a bare '\n' only moves down and keeps the
        // column — every row must end with an explicit '\r\n'. We also paint
        // the full row width so stale cells and panel backgrounds are correct.
        if mode == "none" {
            let mut out = String::new();
            for (y, line) in self.to_lines().into_iter().enumerate() {
                if y > 0 { out.push_str("\r\n"); }
                let w = string_width(&line);
                out.push_str(&line);
                if w < self.width { out.push_str(&" ".repeat(self.width - w)); }
            }
            return out;
        }
        let mut out = String::with_capacity(self.width * self.height * 16);
        for y in 0..self.height {
            if y > 0 { out.push_str("\r\n"); }
            for x in 0..self.width {
                let c = &self.cells[y * self.width + x];
                if c.skip { continue; }
                let mut style = c.style.clone();
                if style.bg.is_none() { style.bg = Some(self.theme.bg.clone()); }
                let code = sgr_style(&style, mode);
                if code.is_empty() { out.push_str("\x1b[0m"); }
                else { out.push_str("\x1b[0;"); out.push_str(&code); out.push('m'); }
                out.push_str(&c.ch);
            }
            out.push_str("\x1b[0m");
        }
        out
    }
}

pub fn wrap_input_lines(text: &str, width: usize) -> Vec<String> {
    // Input wrapping keeps every character (including trailing spaces) so the
    // caret column/row matches what is displayed. Unlike wrap_text this does
    // not trim or collapse whitespace.
    let width = width.max(1);
    let mut out = Vec::new();
    for raw in text.split('\n') {
        if raw.is_empty() { out.push(String::new()); continue; }
        let mut line = String::new();
        let mut used = 0usize;
        for ch in raw.chars() {
            let w = char_width(ch).max(1);
            if used + w > width && !line.is_empty() {
                out.push(line);
                line = String::new();
                used = 0;
            }
            line.push(ch);
            used += w;
        }
        out.push(line);
    }
    if out.is_empty() { out.push(String::new()); }
    out
}

const INPUT_MAX_ROWS: usize = 4;
/// Right-hand padding reserved in the composer for IME preedit text. The
/// terminal draws composition text at the hardware cursor; keeping the caret
/// this far from the box border stops short pinyin/Japanese preedit strings
/// from overwriting or pushing the fixed right border.
const IME_PREEDIT_GUTTER: usize = 12;
fn input_wrap_width(available: usize) -> usize {
    let available = available.max(1);
    let gutter = IME_PREEDIT_GUTTER.min(available / 4);
    available.saturating_sub(gutter).max(1)
}
/// The part of the wrapped input that fits in the box, and the caret inside it.
struct InputView { lines: Vec<String>, caret_row: usize, caret_col: usize }
/// Wraps `input` and scrolls it so the caret line is always among the visible rows.
fn input_view(input: &str, cursor: usize, width: usize, max_rows: usize) -> InputView {
    let before: String = input.chars().take(cursor).collect();
    let prefix = wrap_input_lines(&before.replace('\t', "  "), width);
    let caret_line = prefix.len().saturating_sub(1);
    let caret_col = string_width(prefix.last().map(String::as_str).unwrap_or(""));
    let first = caret_line.saturating_sub(max_rows.max(1) - 1);
    let lines = wrap_input_lines(&input.replace('\t', "  "), width).into_iter().skip(first).take(max_rows.max(1)).collect();
    InputView { lines, caret_row: caret_line - first, caret_col }
}

pub fn char_width(c: char) -> usize { c.width().unwrap_or(0) }
pub fn string_width(s: &str) -> usize { s.width() }
pub fn truncate_width(text: &str, width: usize) -> String {
    if width == 0 { return String::new(); }
    if string_width(text) <= width { return text.to_string(); }
    if width == 1 { return "…".into(); }
    let mut out = String::new(); let mut used = 0usize;
    for ch in text.chars() {
        let w = char_width(ch);
        if used + w + 1 > width { break; }
        out.push(ch); used += w;
    }
    format!("{}…", out.trim_end())
}
pub fn pad_width(text: &str, width: usize, align: &str) -> String {
    let w = string_width(text);
    if w >= width { return text.to_string(); }
    let pad = width - w;
    match align {
        "right" => format!("{}{text}", " ".repeat(pad)),
        "center" => { let left = pad / 2; format!("{}{text}{}", " ".repeat(left), " ".repeat(pad - left)) }
        _ => format!("{text}{}", " ".repeat(pad)),
    }
}
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for raw in text.split('\n') {
        if raw.is_empty() { out.push(String::new()); continue; }
        let mut tokens: Vec<(String, bool)> = Vec::new(); // (text, is_space)
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            if ch.is_whitespace() {
                let mut s = String::new(); while i < chars.len() && chars[i].is_whitespace() { s.push(' '); i += 1; }
                tokens.push((s, true));
            } else if (ch as u32) < 128 {
                let mut s = String::new(); while i < chars.len() && !chars[i].is_whitespace() && (chars[i] as u32) < 128 { s.push(chars[i]); i += 1; }
                tokens.push((s, false));
            } else {
                tokens.push((ch.to_string(), false)); i += 1;
            }
        }
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new(); let mut cur_w = 0usize;
        let push_line = |lines: &mut Vec<String>, cur: &mut String, cur_w: &mut usize| { lines.push(cur.trim_end().to_string()); cur.clear(); *cur_w = 0; };
        for (tok, is_space) in tokens {
            if is_space {
                if !cur.is_empty() && cur_w + 1 <= width { cur.push(' '); cur_w += 1; }
                continue;
            }
            let mut remaining = tok;
            while !remaining.is_empty() {
                let rw = string_width(&remaining);
                if cur_w + rw <= width { cur.push_str(&remaining); cur_w += rw; break; }
                if !cur.is_empty() { push_line(&mut lines, &mut cur, &mut cur_w); }
                if string_width(&remaining) <= width { cur.push_str(&remaining); cur_w = string_width(&remaining); break; }
                // hard split by display width
                let mut piece = String::new(); let mut pw = 0usize; let mut idx = 0usize;
                for (ci, ch) in remaining.chars().enumerate() {
                    let w = char_width(ch);
                    if pw + w > width && idx > 0 { break; }
                    piece.push(ch); pw += w; idx = ci + 1;
                }
                if piece.is_empty() { break; }
                cur.push_str(&piece); cur_w = pw;
                remaining = remaining.chars().skip(idx).collect();
                if !remaining.is_empty() { push_line(&mut lines, &mut cur, &mut cur_w); }
            }
        }
        lines.push(cur.trim_end().to_string());
        // preserve original trailing empty line? raw non-empty so at least one line
        out.extend(lines);
    }
    if out.is_empty() { out.push(String::new()); }
    out
}

// Wrap overlay text to the popup inner width, preserving leading indentation.
fn wrap_popup_lines(lines: &[String], width: usize) -> Vec<String> {
    let width = width.max(4);
    let mut out = Vec::new();
    for raw in lines {
        for sub in raw.split('\n') {
            if sub.trim().is_empty() { out.push(String::new()); continue; }
            let lead: String = sub.chars().take_while(|c| *c == ' ').collect();
            let body = &sub[lead.len()..];
            let avail = width.saturating_sub(string_width(&lead)).max(4);
            for part in wrap_text(body, avail) { out.push(format!("{lead}{part}")); }
        }
    }
    if out.is_empty() { out.push(String::new()); }
    out
}
fn wrap_context_lines(lines: &[String], width: usize) -> Vec<String> {
    let width = width.max(4);
    let mut out = Vec::new();
    for raw in lines {
        for sub in raw.split('\n') {
            if sub.trim().is_empty() { out.push(String::new()); continue; }
            let mut cur = String::new(); let mut cw = 0usize;
            for ch in sub.chars() {
                let w = char_width(ch);
                if w == 0 { cur.push(ch); continue; }
                if cw + w > width && !cur.is_empty() { out.push(cur.trim_end().to_string()); cur.clear(); cw = 0; }
                cur.push(ch); cw += w;
            }
            if !cur.is_empty() { out.push(cur.trim_end().to_string()); }
        }
    }
    if out.is_empty() { out.push(String::new()); }
    out
}
fn overlay_wrapped_lines(title: &str, lines: &[String], width: usize) -> Vec<String> {
    if title.starts_with("CONTEXT TIDE") { wrap_context_lines(lines, width) } else { wrap_popup_lines(lines, width) }
}
fn popup_text_width(cols: usize, max_box_w: usize) -> usize {
    let w = (cols.saturating_sub(6)).min(max_box_w).max(48);
    w.saturating_sub(4)
}
fn write_wrapped(screen: &mut Screen, x: usize, y: usize, text: &str, style: Style, width: usize, max_lines: usize) -> usize {
    let wrapped = wrap_popup_lines(&[text.to_string()], width);
    let mut n = 0usize;
    for line in wrapped.iter().take(max_lines) {
        if y + n >= screen.height { break; }
        screen.write(x, y + n, line, style.clone(), width);
        n += 1;
    }
    n.max(1)
}
fn write_popup_footer(screen: &mut Screen, x: usize, bottom_y: usize, text: &str, style: Style, width: usize) {
    let wrapped = wrap_popup_lines(&[text.to_string()], width);
    let start = bottom_y.saturating_sub(wrapped.len().saturating_sub(1));
    for (i, line) in wrapped.iter().enumerate() {
        if start + i >= screen.height { break; }
        screen.write(x, start + i, line, style.clone(), width);
    }
}
fn write_context_overlay_line(screen: &mut Screen, x: usize, y: usize, line: &str, t: &Theme, cw: usize) {
    if line.is_empty() { return; }
    if line.starts_with('✓') {
        screen.write(x, y, line, Style::new().fg(&t.green).bg(&t.overlay_bg).bold(), cw);
        return;
    }
    let label: String = line.chars().take(10).collect();
    if !["Context", "Window", "Saved", "Prompt", "History", "Cost"].iter().any(|l| label.starts_with(l)) {
        screen.write(x, y, line, Style::new().fg(&t.text).bg(&t.overlay_bg), cw);
        return;
    }
    let mut cx = screen.write(x, y, &label, Style::new().fg(&t.accent).bg(&t.overlay_bg).bold(), cw);
    let rest: String = line.chars().skip(10).collect();
    let pct = line.split('%').next().and_then(|s| s.split_whitespace().last()).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let bar_color = if pct >= 86.0 { &t.red } else if pct >= 68.0 { &t.amber } else { &t.accent };
    for ch in rest.chars() {
        if cx >= x + cw { break; }
        let style = match ch {
            '█' => Style::new().fg(bar_color).bg(&t.overlay_bg).bold(),
            '░' => Style::new().fg(&t.ctx_bar_empty).bg(&t.overlay_bg),
            '[' | ']' => Style::new().fg(bar_color).bg(&t.overlay_bg).bold(),
            '·' | '→' => Style::new().fg(&t.faint).bg(&t.overlay_bg),
            _ => Style::new().fg(&t.text).bg(&t.overlay_bg),
        };
        cx = screen.write(cx, y, &ch.to_string(), style, (x + cw).saturating_sub(cx));
    }
}
fn popup_text_rows(rows: usize) -> usize {
    let h = (rows.saturating_sub(4)).min(28).max(12);
    h.saturating_sub(4)
}
fn overlay_text_height(title: &str, lines: &[String], cols: usize, rows: usize) -> usize {
    let max_h = (rows.saturating_sub(4)).min(28).max(12);
    if title.starts_with("CONTEXT TIDE") {
        let w = (cols.saturating_sub(6)).min(100).max(48);
        let cw = w.saturating_sub(4);
        let n = overlay_wrapped_lines(title, lines, cw).len();
        (n + 5).clamp(8, max_h)
    } else {
        max_h
    }
}
fn overlay_text_rows(title: &str, lines: &[String], cols: usize, rows: usize) -> usize {
    overlay_text_height(title, lines, cols, rows).saturating_sub(4)
}

// ── key types ───────────────────────────────────────────────────────────
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TuiKey { pub name: String, pub text: Option<String>, pub ctrl: bool, pub shift: bool, pub alt: bool }
impl TuiKey {
    pub fn named(name: &str) -> Self { Self { name: name.into(), text: None, ctrl: false, shift: false, alt: false } }
    pub fn ch(text: &str) -> Self { Self { name: "char".into(), text: Some(text.into()), ctrl: false, shift: false, alt: false } }
    pub fn ctrl(c: &str) -> Self { Self { name: c.to_lowercase(), text: Some(c.into()), ctrl: true, shift: false, alt: false } }
    pub fn shift_tab() -> Self { Self { name: "tab".into(), text: None, ctrl: false, shift: true, alt: false } }
    pub fn tab() -> Self { Self { name: "tab".into(), text: None, ctrl: false, shift: false, alt: false } }
    pub fn enter() -> Self { Self::named("enter") }
    pub fn escape() -> Self { Self::named("escape") }
    pub fn backspace() -> Self { Self::named("backspace") }
    pub fn delete() -> Self { Self::named("delete") }
    pub fn up() -> Self { Self::named("up") }
    pub fn down() -> Self { Self::named("down") }
    pub fn left() -> Self { Self::named("left") }
    pub fn right() -> Self { Self::named("right") }
    pub fn home() -> Self { Self::named("home") }
    pub fn end() -> Self { Self::named("end") }
    pub fn page_up() -> Self { Self::named("pgup") }
    pub fn page_down() -> Self { Self::named("pgdn") }
    pub fn paste(text: &str) -> Self { Self { name: "paste".into(), text: Some(text.into()), ctrl: false, shift: false, alt: false } }
}

// ── app state ───────────────────────────────────────────────────────────
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenKind { Trust, Setup, Ready, Launch, Main }

#[derive(Clone, Debug)]
pub struct TuiInit {
    pub skip_launch: bool,
    pub initial_screen: Option<ScreenKind>,
    pub cols: usize,
    pub rows: usize,
    pub color_mode: Option<String>,
    pub clock_text: Option<String>,
    pub now_ms: Option<u64>,
}
impl Default for TuiInit { fn default() -> Self { Self { skip_launch: false, initial_screen: None, cols: 108, rows: 32, color_mode: None, clock_text: None, now_ms: None } } }

#[derive(Clone, Debug)]
pub struct Onboarding {
    pub trust_index: usize,
    pub setup_step: String, // connect | models
    pub connect_index: usize,
    pub provider_kind: String,
    pub base_url: String,
    pub api_key: String,
    pub resolved_kind: Option<String>,
    pub provider_id: Option<String>,
    pub error: Option<String>,
    pub fetching: bool,
    pub models: Vec<String>,
    pub selected: BTreeSet<String>,
    pub model_index: usize,
}
impl Default for Onboarding {
    fn default() -> Self { Self { trust_index: 0, setup_step: "connect".into(), connect_index: 0, provider_kind: "auto".into(), base_url: String::new(), api_key: String::new(), resolved_kind: None, provider_id: None, error: None, fetching: false, models: vec![], selected: BTreeSet::new(), model_index: 0 } }
}

#[derive(Clone, Debug)]
pub struct ProviderEdit {
    pub id: Option<String>,
    pub kind: String,
    pub base_url: String,
    pub api_key: String,
    pub models: Vec<String>,
    pub field: usize, // 0 kind, 1 base url, 2 api key
    pub message: Option<String>,
}
#[derive(Clone, Debug)]
pub enum SessionMode {
    List,
    Search,
    ConfirmDelete { id: String, title: String, choice: usize },
}
#[derive(Clone, Debug)]
pub struct TreeEntry { pub block_index: usize, pub depth: usize, pub label: String, pub preview: String, pub meta: String }
#[derive(Clone, Debug)]
pub enum Overlay {
    ProviderList { index: usize, message: Option<String> },
    ProviderEdit { edit: ProviderEdit, message: Option<String> },
    ProviderConfirmDelete { id: String, index: usize },
    Model { index: usize, entries: Vec<(String, String)>, effort: String, effort_index: usize, message: Option<String> },
    Sessions { index: usize, query: String, mode: SessionMode, entries: Vec<SessionMeta>, message: Option<String> },
    Tree { index: usize, entries: Vec<TreeEntry> },
    Text { title: String, lines: Vec<String>, scroll: usize },
    Help { scroll: usize },
}
#[derive(Clone, Debug)]
pub struct PopupMatch { pub name: String, pub args: String, pub description: String }
#[derive(Clone, Debug)]
pub struct Popup { pub kind: String, pub matches: Vec<PopupMatch>, pub index: usize }

#[derive(Clone, Debug)]
pub struct AssistantUsage { pub input_tokens: u64, pub output_tokens: u64, pub reasoning_tokens: u64, pub cache_hit_rate: f64 }
pub fn token_speed(usage: &AssistantUsage, latency_ms: Option<u64>, ttft_ms: Option<u64>) -> Option<f64> {
    // Match OpenCode: generated = output + reasoning tokens, divided by the decode window
    // (stream end - first token), so TTFT/prefill is excluded from the denominator.
    let tokens = usage.output_tokens.saturating_add(usage.reasoning_tokens);
    if tokens == 0 { return None; }
    let latency = latency_ms?;
    let decode_ms = match ttft_ms { Some(ttft) => latency.saturating_sub(ttft), None => latency };
    if decode_ms == 0 { return None; }
    Some(tokens as f64 / (decode_ms as f64 / 1000.0))
}
#[derive(Clone, Debug)]
pub enum Block {
    User { text: String, clock: Option<String>, images: usize },
    Assistant { text: String, reasoning: String, latency_ms: Option<u64>, ttft_ms: Option<u64>, usage: Option<AssistantUsage>, resumed: bool },
    Tool { id: String, name: String, args_summary: String, output: String, status: String, duration_ms: Option<u64>, started_at: u64, expanded: bool },
    Notice { tone: String, text: String },
    Divider { label: String },
    Error { message: String },
}
#[derive(Clone, Debug)]
pub struct ApprovalPrompt { pub id: u64, pub tool: String, pub risk: String, pub reason: String, pub target: String, pub args: Value, pub index: usize }
#[derive(Clone, Debug)]
pub struct Streaming { pub text: String, pub reasoning: String, pub started_at: u64 }

pub struct TuiApp {
    pub host: Arc<Host>,
    pub launch_options: TuiLaunchOptions,
    pub init_opts: TuiInit,
    pub cols: usize,
    pub rows: usize,
    pub screen: ScreenKind,
    pub onboarding: Onboarding,
    pub input: String,
    pub cursor: usize,
    pub input_history: Vec<String>,
    pub history_index: Option<usize>,
    pub attachments: Vec<String>,
    pub overlay: Option<Overlay>,
    pub popup: Option<Popup>,
    pub runtime: Option<Arc<AsyncMutex<SessionRuntime>>>,
    pub runtime_id: Option<String>,
    pub title: String,
    pub title_auto: bool,
    pub mode: String,
    pub selection: Option<Selection>,
    pub transcript: Vec<Block>,
    pub streaming: Option<Streaming>,
    pub thinking_started_at: Option<u64>,
    pub ledger: Option<Ledger>,
    pub running: bool,
    pub queue: Vec<String>,
    pub scroll: usize,
    pub max_scroll: usize,
    pub measured_max_scroll: StdCell<usize>,
    pub layout_cache: RefCell<Option<LayoutCache>>,
    pub expanded_tools: BTreeSet<String>,
    pub tick_count: u64,
    pub toast: Option<(String, String, u64)>,
    pub update_prompt: Option<UpdateInfo>,
    pub exited: bool,
    pub exit_code: i32,
    pub theme_name: String,
    pub themes: BTreeMap<String, Theme>,
    pub color_mode: String,
    pub clock_text: Option<String>,
    pub now_ms_override: Option<u64>,
    pub event_rx: mpsc::UnboundedReceiver<Value>,
    pub cancel_flag: Option<Arc<AtomicBool>>,
    pub new_session_hit: Option<(usize, usize, usize, usize)>,
    pub force_redraw: bool,
    pub launch_update_notice: Option<String>,
    pub capability_notice_shown: bool,
    pub pending_mouse_click: Option<(usize, usize)>,
    pub last_input_blink: bool,
    pub composer_focused: bool,
    pub approvals: VecDeque<ApprovalPrompt>,
    pub approval_senders: Arc<std::sync::Mutex<BTreeMap<u64, tokio::sync::oneshot::Sender<ApprovalDecision>>>>,
}

impl TuiApp {
    pub async fn create(host: Arc<Host>, launch_options: TuiLaunchOptions, init: TuiInit) -> Result<Self> {
        let (tx, rx) = mpsc::unbounded_channel::<Value>();
        host.set_event_sink(Some(Arc::new(move |ev| { let _ = tx.send(ev); })));
        let approval_senders: Arc<std::sync::Mutex<BTreeMap<u64, tokio::sync::oneshot::Sender<ApprovalDecision>>>> = Arc::new(std::sync::Mutex::new(BTreeMap::new()));
        {
            let senders = approval_senders.clone();
            let seq = Arc::new(AtomicU64::new(1));
            let ev_host = host.clone();
            host.set_approval_handler(Arc::new(move |req: ApprovalRequest| {
                let id = seq.fetch_add(1, Ordering::SeqCst);
                let (resp_tx, resp_rx) = tokio::sync::oneshot::channel::<ApprovalDecision>();
                senders.lock().unwrap().insert(id, resp_tx);
                ev_host.emit(json!({
                    "type": "approval_request", "id": id, "tool": req.tool, "risk": req.risk,
                    "reason": req.reason, "target": req.target, "args": req.args, "sessionId": req.session_id
                }));
                Box::pin(async move { resp_rx.await.unwrap_or(ApprovalDecision::Deny) })
            }));
        }
        let mut themes = builtin_themes();
        let ext = host.extensions();
        for (name, palette) in &ext.extra_themes { let base = themes.get("abyss").cloned().unwrap_or_else(|| Theme::base("Custom")).from_override(palette); themes.insert(name.clone(), Theme { label: name.clone(), ..base }); }
        let cfg = host.config();
        let theme_name = if themes.contains_key(&cfg.theme) { cfg.theme.clone() } else { "abyss".into() };
        let color_mode = init.color_mode.clone().unwrap_or_else(|| resolve_color_mode(&std::env::vars().collect()));
        let mut app = Self {
            host: host.clone(), launch_options: launch_options.clone(), init_opts: init.clone(), cols: init.cols, rows: init.rows, screen: ScreenKind::Launch,
            onboarding: Onboarding::default(), input: String::new(), cursor: 0, input_history: vec![], history_index: None, attachments: vec![], overlay: None, popup: None,
            runtime: None, runtime_id: None, title: "New session".into(), title_auto: true, mode: if host.trusted() { host.effective_mode() } else { "plan".into() },
            selection: host.selection(), transcript: vec![], streaming: None, thinking_started_at: None, ledger: None, running: false, queue: vec![], scroll: 0, max_scroll: 0, measured_max_scroll: StdCell::new(0), layout_cache: RefCell::new(None), expanded_tools: BTreeSet::new(), tick_count: 0,
            toast: None, update_prompt: None, exited: false, exit_code: 0, theme_name, themes, color_mode, clock_text: init.clock_text.clone(), now_ms_override: init.now_ms,
            event_rx: rx, cancel_flag: None, new_session_hit: None, force_redraw: true, launch_update_notice: None, capability_notice_shown: false, pending_mouse_click: None,
            last_input_blink: init.now_ms.map(|ms| (ms / INPUT_BLINK_MS) % 2 == 0).unwrap_or(true), composer_focused: false,
            approvals: VecDeque::new(), approval_senders,
        };
        if let Some(screen) = init.initial_screen { app.screen = screen; if screen == ScreenKind::Setup { app.prepare_setup_from_config(); } }
        else if !host.trusted() { app.screen = ScreenKind::Trust; }
        else if app.needs_setup() { app.prepare_setup_from_config(); app.screen = ScreenKind::Setup; }
        else if init.skip_launch { app.enter_main().await?; }
        else { app.screen = ScreenKind::Launch; }
        Ok(app)
    }
    pub fn now_ms(&self) -> u64 { self.now_ms_override.unwrap_or_else(|| now_ms() as u64) }
    pub fn input_blink_visible(&self) -> bool { (self.now_ms() / INPUT_BLINK_MS) % 2 == 0 }
    fn input_focused(&self) -> bool { self.composer_focused && self.overlay.is_none() && self.update_prompt.is_none() && self.approvals.is_empty() }
    pub fn focus_composer(&mut self) { self.composer_focused = true; self.force_redraw = true; }
    pub fn blur_composer(&mut self) { self.composer_focused = false; self.force_redraw = true; }
    pub fn theme(&self) -> Theme { self.themes.get(&self.theme_name).cloned().unwrap_or_else(|| Theme::base("Abyss")) }
    pub fn clock_label(&self) -> String { self.clock_text.clone().unwrap_or_else(|| format_clock(Some(&now_iso()))) }
    pub fn toast(&mut self, text: &str, tone: &str) { self.toast = Some((text.to_string(), tone.into(), self.now_ms() + 3200)); self.force_redraw = true; }
    pub fn prepare_setup_from_config(&mut self) {
        let sel = self.host.selection();
        let kind = sel.as_ref().map(|s| s.provider_kind.clone()).filter(|k| PROVIDER_KINDS.contains(&k.as_str())).unwrap_or_else(|| "auto".into());
        let base_url = sel.as_ref().map(|s| s.base_url.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| provider_kind_base_url(&kind).to_string());
        self.onboarding = Onboarding { provider_kind: kind, base_url, ..Default::default() };
    }
    pub fn needs_setup(&self) -> bool {
        let Some(sel) = self.host.selection() else { return true; };
        if sel.base_url.is_empty() || sel.model.is_empty() { return true; }
        if is_local_base_url(&sel.base_url) { return false; }
        self.host.resolve_key(&sel.provider).is_empty()
    }
    pub fn setup_cycle_provider(&mut self, delta: i32) {
        let idx = PROVIDER_KINDS.iter().position(|k| *k == self.onboarding.provider_kind).unwrap_or(0) as i32;
        let len = PROVIDER_KINDS.len() as i32;
        let next = ((idx + delta) % len + len) % len;
        self.onboarding.provider_kind = PROVIDER_KINDS[next as usize].to_string();
        if self.onboarding.base_url.is_empty() { self.onboarding.base_url = provider_kind_base_url(&self.onboarding.provider_kind).to_string(); }
        self.force_redraw = true;
    }
    pub async fn enter_main(&mut self) -> Result<()> {
        self.screen = ScreenKind::Main;
        let rt = if let Some(fork) = self.launch_options.fork.clone() {
            self.host.fork_runtime(&fork).await?
        } else if let Some(resume) = self.launch_options.resume.clone() {
            self.host.resume_session(Some(&resume), false).await?
        } else {
            match self.host.resume_session(Some("last"), false).await {
                Ok(r) => r,
                Err(e) if e.code == "NO_SESSION" => self.host.new_session(None).await?,
                Err(e) => return Err(e),
            }
        };
        self.attach_runtime(rt).await?;
        self.announce_route_capabilities();
        self.force_redraw = true;
        Ok(())
    }
    /// One-time startup warning when the current route silently drops model features
    /// (e.g. a gateway without the DeepSeek beta endpoint: native prefix continuation
    /// degrades to a user "Continue" turn, strict/server tools are off).
    pub fn announce_route_capabilities(&mut self) {
        if self.capability_notice_shown { return; }
        self.capability_notice_shown = true;
        let Some(sel) = self.selection.clone().or_else(|| self.host.selection()) else { return; };
        let client = self.host.client();
        let caps = crate::host::route_capabilities(&self.host.config(), &sel, client.as_ref());
        let degraded: Vec<String> = caps["degraded"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        if degraded.is_empty() { return; }
        let text = format!("Route {}/{} · capability degraded: {}", sel.provider, sel.model, degraded.join("; "));
        self.transcript.push(Block::Notice { tone: "warning".into(), text });
    }
    async fn attach_runtime(&mut self, rt: Arc<AsyncMutex<SessionRuntime>>) -> Result<()> {
        let (id, meta, selection, mode, ledger, messages, cancel_flag, stats) = {
            let r = rt.lock().await;
            let stats = r.meta.extra.get("assistantStats").cloned().unwrap_or(Value::Null);
            (r.id.clone(), r.meta.clone(), r.selection.clone(), r.mode.clone(), r.ledger.clone().or_else(|| r.engine.state.last_ledger.as_ref().and_then(|v| serde_json::from_value::<Ledger>(v.clone()).ok())), r.messages(), r.cancel_flag.clone(), stats)
        };
        self.runtime = Some(rt); self.runtime_id = Some(id); self.title = meta.title.clone(); self.title_auto = meta.title_auto;
        self.mode = mode; self.selection = selection.or_else(|| self.host.selection()); self.ledger = ledger; self.cancel_flag = Some(cancel_flag);
        self.transcript = transcript_from_messages(&messages, &stats);
        self.running = false; self.streaming = None; self.thinking_started_at = None; self.scroll = 0;
        Ok(())
    }
    pub fn select_model_info(&self) -> Option<&ModelInfo> { self.selection.as_ref().map(|s| &s.info) }
    pub fn current_context_window(&self) -> u64 { self.selection.as_ref().map(|s| s.info.context_window).or_else(|| self.ledger.as_ref().map(|l| l.window)).unwrap_or(0) }

    // ── input editing ───────────────────────────────────────────────────
    pub fn insert_input(&mut self, text: &str) {
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let idx = self.byte_index(self.cursor);
        self.input.insert_str(idx, &normalized);
        self.cursor += normalized.chars().count();
        self.after_input_change();
    }
    pub fn clear_input(&mut self) { self.input.clear(); self.cursor = 0; self.popup = None; self.force_redraw = true; }
    fn byte_index(&self, char_idx: usize) -> usize { self.input.char_indices().nth(char_idx).map(|(i, _)| i).unwrap_or(self.input.len()) }
    fn input_chars(&self) -> Vec<char> { self.input.chars().collect() }
    fn delete_before_cursor(&mut self) { if self.cursor > 0 { let idx = self.byte_index(self.cursor - 1); self.input.remove(idx); self.cursor -= 1; self.after_input_change(); } }
    fn delete_at_cursor(&mut self) { if self.cursor < self.input.chars().count() { let idx = self.byte_index(self.cursor); self.input.remove(idx); self.after_input_change(); } }
    fn after_input_change(&mut self) {
        self.force_redraw = true;
        self.update_popup();
    }
    pub fn update_popup(&mut self) {
        if !self.input.starts_with('/') || self.overlay.is_some() || !matches!(self.screen, ScreenKind::Main | ScreenKind::Launch) || self.input.contains('\n') { self.popup = None; return; }
        let first = self.input.split_whitespace().next().unwrap_or("/");
        if self.input.contains(' ') && self.input.ends_with(' ') { self.popup = None; return; }
        let query = first.trim_start_matches('/').to_lowercase();
        if self.input.starts_with('/') && !self.input.contains(char::is_whitespace) {
            let matches: Vec<PopupMatch> = self.all_slash_commands().into_iter().filter(|c| c.name.to_lowercase().starts_with(&query) || c.name.to_lowercase().contains(&query)).collect();
            if matches.is_empty() { self.popup = None; } else {
                let idx = self.popup.as_ref().map(|p| p.index.min(matches.len().saturating_sub(1))).unwrap_or(0);
                self.popup = Some(Popup { kind: "slash".into(), matches, index: idx });
            }
        } else { self.popup = None; }
    }
    pub fn all_slash_commands(&self) -> Vec<PopupMatch> {
        let mut list = vec![
            ("help", "?", "", "key map, panels and context tiers"),
            ("model", "models", "", "open the model deck: switch model, effort"),
            ("provider", "providers", "", "manage provider connections, keys and model lists"),
            ("mode", "", "[plan|suggest|auto-edit|full-auto]", "cycle or set the approval mode"),
            ("plan", "", "", "enter read-only plan mode"),
            ("yolo", "", "", "enter full-auto mode"),
            ("goal", "", "[objective | pause | resume | done | clear]", "persistent goal"),
            ("context", "tide", "", "inspect the context ledger, hold band and chronicles"),
            ("thinking", "", "", "expand or collapse the latest thinking block"),
            ("compact", "", "", "compact older history into the rolling checkpoint now"),
            ("memory", "", "", "open the memory vault"),
            ("remember", "", "<fact>", "save a durable project/user memory"),
            ("tasks", "", "", "background shell tasks and their output"),
            ("agents", "", "", "subagent conversations and reports"),
            ("workflows", "", "", "workflow definitions and runs"),
            ("sessions", "resume", "", "search and resume sessions; d deletes"),
            ("tree", "", "", "conversation tree: jump to any question"),
            ("new", "", "", "start a new session"),
            ("fork", "", "", "fork the current session"),
            ("rename", "", "[title]", "rename this session"),
            ("archive", "", "", "archive this session and start fresh"),
            ("delete", "", "", "delete this session after confirmation"),
            ("rewind", "", "", "restore files and conversation before a user turn"),
            ("copy", "", "", "copy the last assistant answer"),
            ("export", "", "[path]", "export this transcript as markdown"),
            ("theme", "", "[abyss|dawn|kelp|mono]", "cycle or set the TUI palette"),
            ("image", "attach", "<path> | clear", "attach a workspace image to the next prompt"),
            ("prompt", "template", "[name] [text]", "expand a prompt template into the composer"),
            ("mcp", "", "", "MCP servers, tools and resources"),
            ("ext", "extensions", "", "extension packages, commands, prompts and themes"),
            ("status", "usage", "", "session, route, usage and state report"),
            ("trust", "", "", "trust this workspace after confirmation"),
            ("update", "", "", "check for a newer HarDeep release"),
            ("quit", "exit", "", "leave the TUI cleanly"),
        ].into_iter().map(|(name, aliases, args, desc)| PopupMatch { name: name.into(), args: if args.is_empty() { aliases.into() } else { args.into() }, description: desc.into() }).collect::<Vec<_>>();
        for alias in [("models", "model"), ("providers", "provider"), ("resume", "sessions"), ("tide", "context"), ("? ", "help")] { let _ = alias; }
        for p in self.host.extensions().prompts.values() { list.push(PopupMatch { name: p.name.clone(), args: p.argument_hint.clone(), description: p.description.clone() }); }
        list
    }
    pub fn last_assistant_text(&self) -> String {
        for b in self.transcript.iter().rev() { if let Block::Assistant { text, .. } = b { if !text.trim().is_empty() { return text.clone(); } } }
        String::new()
    }

    // ── event drain / tick ──────────────────────────────────────────────
    pub async fn tick(&mut self) {
        self.tick_count += 1;
        let mut events = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() { events.push(ev); }
        for ev in events { self.process_event(ev).await; }
        if self.running || self.streaming.is_some() { self.force_redraw = true; }
        if let Some((_, _, until)) = &self.toast { if self.now_ms() > *until { self.toast = None; self.force_redraw = true; } }
        let blink = self.input_blink_visible();
        if blink != self.last_input_blink {
            self.last_input_blink = blink;
            if matches!(self.screen, ScreenKind::Main | ScreenKind::Launch) && self.input_focused() { self.force_redraw = true; }
        }
    }
    async fn process_event(&mut self, ev: Value) {
        self.force_redraw = true;
        let typ = ev.get("type").and_then(Value::as_str).unwrap_or("");
        match typ {
            "approval_request" => {
                if let Some(id) = ev.get("id").and_then(Value::as_u64) {
                    self.approvals.push_back(ApprovalPrompt {
                        id,
                        tool: ev.get("tool").and_then(Value::as_str).unwrap_or("tool").to_string(),
                        risk: ev.get("risk").and_then(Value::as_str).unwrap_or("").to_string(),
                        reason: ev.get("reason").and_then(Value::as_str).unwrap_or("").to_string(),
                        target: ev.get("target").and_then(Value::as_str).unwrap_or("").to_string(),
                        args: ev.get("args").cloned().unwrap_or_else(|| json!({})),
                        index: 0,
                    });
                }
            }
            "turn_start" => { self.running = true; self.streaming = Some(Streaming { text: String::new(), reasoning: String::new(), started_at: self.now_ms() }); self.thinking_started_at = None; if self.title == "New session" || self.title == "Untitled session" { self.title_auto = true; } }
            "request_start" => {
                let now = self.now_ms();
                if self.streaming.is_none() { self.streaming = Some(Streaming { text: String::new(), reasoning: String::new(), started_at: now }); }
                let thinking = ev.get("thinking").and_then(Value::as_bool).unwrap_or(false);
                self.thinking_started_at = if thinking { Some(now) } else { None };
            }
            "user_message" => {
                let text = ev.get("text").and_then(Value::as_str).unwrap_or("").to_string();
                let images = ev.get("images").and_then(Value::as_u64).unwrap_or(0) as usize;
                if self.title_auto && (self.title == "New session" || self.title == "Untitled session") { self.title = title_from_prompt(&json!(text), 48); self.title_auto = false; }
                self.transcript.push(Block::User { text: text.clone(), clock: Some(self.clock_label()), images });
                self.scroll = 0;
            }
            "reasoning_delta" => {
                let d = ev.get("delta").and_then(Value::as_str).unwrap_or("").to_string();
                let now = self.now_ms();
                if let Some(s) = &mut self.streaming { s.reasoning.push_str(&d); } else { self.streaming = Some(Streaming { text: String::new(), reasoning: d, started_at: now }); }
                if self.thinking_started_at.is_none() { self.thinking_started_at = Some(now); }
            }
            "text_delta" => {
                let d = ev.get("delta").and_then(Value::as_str).unwrap_or("").to_string();
                let now = self.now_ms();
                if let Some(s) = &mut self.streaming { s.text.push_str(&d); } else { self.streaming = Some(Streaming { text: d, reasoning: String::new(), started_at: now }); }
            }
            "assistant_message" => {
                let msg_val = ev.get("message").cloned().unwrap_or(Value::Null);
                let msg: Message = serde_json::from_value(msg_val).unwrap_or_else(|_| Message::new("assistant", json!("")));
                let text = msg.text();
                let reasoning = msg.reasoning_content.clone().unwrap_or_default();
                let has_tools = msg.tool_calls.as_ref().map(|c| !c.is_empty()).unwrap_or(false);
                let usage = ev.get("usage").and_then(|u| serde_json::from_value::<Usage>(u.clone()).ok()).map(|u| AssistantUsage { input_tokens: u.input_tokens, output_tokens: u.output_tokens, reasoning_tokens: u.reasoning_tokens, cache_hit_rate: u.cache_hit_rate });
                if !text.trim().is_empty() || !reasoning.trim().is_empty() {
                    self.transcript.push(Block::Assistant { text, reasoning, latency_ms: ev.get("latencyMs").and_then(Value::as_u64), ttft_ms: ev.get("ttftMs").and_then(Value::as_u64), usage: usage.clone(), resumed: false });
                }
                self.streaming = None;
                self.thinking_started_at = None;
                let _ = has_tools;
                self.record_assistant_stat(usage.as_ref(), ev.get("latencyMs").and_then(Value::as_u64));
            }
            "tool_start" => {
                let id = ev.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let name = ev.get("name").and_then(Value::as_str).unwrap_or("tool").to_string();
                let args = ev.get("args").cloned().unwrap_or_else(|| json!({}));
                let args_summary = summarize_tool_args(&name, &args);
                self.transcript.push(Block::Tool { id, name, args_summary, output: String::new(), status: "running".into(), duration_ms: None, started_at: self.now_ms(), expanded: false });
                self.streaming = None;
                self.thinking_started_at = None;
                self.scroll = 0;
            }
            "tool_end" => {
                let id = ev.get("id").and_then(Value::as_str).unwrap_or("");
                let output = ev.get("output").and_then(Value::as_str).unwrap_or("").to_string();
                let status = ev.get("status").and_then(Value::as_str).unwrap_or("done").to_string();
                let duration_ms = ev.get("durationMs").and_then(Value::as_u64);
                for b in self.transcript.iter_mut().rev() { if let Block::Tool { id: bid, output: bo, status: bs, duration_ms: bd, .. } = b { if bid == id { *bo = output; *bs = status; *bd = duration_ms; break; } } }
                self.scroll = 0;
            }
            "context" => {
                if let Some(ledger) = ev.get("ledger") {
                    if let Ok(l) = serde_json::from_value::<Ledger>(ledger.clone()) {
                        let auto_compacted = l.compacted && ev.get("manual").and_then(Value::as_bool) != Some(true);
                        self.ledger = Some(l);
                        if auto_compacted && !matches!(self.transcript.last(), Some(Block::Divider { .. })) {
                            self.transcript.push(Block::Divider { label: "compact".into() });
                            self.scroll = 0;
                        }
                    }
                }
            }
            "steering_injected" => {
                if let Some(text) = ev.get("text").and_then(Value::as_str) {
                    if let Some(pos) = self.queue.iter().position(|q| q == text) { self.queue.remove(pos); }
                    self.toast("steering delivered", "accent");
                }
            }
            "steering_returned" => {
                if let Some(msgs) = ev.get("messages").and_then(Value::as_array) {
                    let pending: Vec<String> = msgs.iter().filter_map(Value::as_str).map(String::from).collect();
                    if !pending.is_empty() { self.queue = pending; }
                }
            }
            "turn_end" => {
                self.running = false; self.streaming = None; self.thinking_started_at = None;
                let status = ev.get("status").and_then(Value::as_str).unwrap_or("completed");
                if status != "completed" {
                    let msg = ev.get("error").and_then(Value::as_str).unwrap_or(if status == "aborted" { "Aborted by user" } else { "Turn failed" }).to_string();
                    if !self.transcript.iter().rev().take(1).any(|b| matches!(b, Block::Error { message } if message == &msg)) { self.transcript.push(Block::Error { message: msg }); }
                }
                if status == "completed" {
                    let next = if !self.queue.is_empty() { Some(self.queue.remove(0)) } else { None };
                    if let Some(text) = next { self.spawn_turn(text); }
                } else if !self.queue.is_empty() {
                    // Pi-style abort/error: do not auto-run queued follow-ups.
                    // Return them to the composer so the user decides what to send.
                    let restored = self.queue.join("\n");
                    self.queue.clear();
                    if self.input.trim().is_empty() { self.input = restored; self.cursor = self.input.chars().count(); }
                    self.toast("queued message returned to composer", "warning");
                }
            }
            "error" | "client_error" => {
                if let Some(msg) = ev.get("message").and_then(Value::as_str) { if !self.transcript.iter().rev().take(1).any(|b| matches!(b, Block::Error { message } if message == msg)) { self.transcript.push(Block::Error { message: msg.to_string() }); } }
            }
            "mode_change" => { if let Some(m) = ev.get("mode").and_then(Value::as_str) { self.mode = m.to_string(); } }
            "provider_retry" => { let msg = format!("retrying provider ({}/{})", ev.get("attempt").and_then(Value::as_u64).unwrap_or(0), ev.get("maxRetries").and_then(Value::as_u64).unwrap_or(0)); self.toast(&msg, "warning"); }
            _ => {}
        }
    }
    fn record_assistant_stat(&mut self, _usage: Option<&AssistantUsage>, _latency: Option<u64>) {
        // persisted stats are appended by the runtime via metadata on completion; live blocks already hold usage
    }
    fn spawn_turn(&mut self, text: String) {
        let Some(rt) = self.runtime.clone() else { self.toast("No active session", "error"); return; };
        let host = self.host.clone();
        let images = std::mem::take(&mut self.attachments);
        self.running = true;
        self.streaming = Some(Streaming { text: String::new(), reasoning: String::new(), started_at: self.now_ms() });
        self.thinking_started_at = None;
        self.scroll = 0;
        let external_cancel = self.cancel_flag.clone();
        tokio::spawn(async move {
            let mut r = rt.lock().await;
            if let Err(e) = r.send_message(&text, images, external_cancel).await {
                host.emit(json!({"type": "client_error", "message": e.message}));
                host.emit(json!({"type": "turn_end", "status": "error", "error": e.message}));
            }
        });
    }

    // ── actions ─────────────────────────────────────────────────────────
    pub async fn handle_key(&mut self, key: TuiKey) -> Result<()> {
        self.force_redraw = true;
        if !self.approvals.is_empty() {
            return Ok(self.handle_approval_key(&key));
        }
        if self.update_prompt.is_some() {
            return self.handle_update_prompt_key(&key).await;
        }
        if key.ctrl && key.name == "c" {
            if let Some(flag) = &self.cancel_flag { if self.running { flag.store(true, Ordering::SeqCst); self.toast("cancelling…", "warning"); return Ok(()); } }
            self.exited = true; self.exit_code = 0; return Ok(());
        }
        if let Some(overlay) = self.overlay.clone() { return self.handle_overlay_key(key, overlay).await; }
        if matches!(self.screen, ScreenKind::Launch | ScreenKind::Main)
            && matches!(key.name.as_str(), "char" | "paste" | "backspace" | "delete" | "tab")
            && !self.composer_focused {
            self.composer_focused = true;
            self.force_redraw = true;
        }
        match self.screen {
            ScreenKind::Trust => self.handle_trust_key(key).await,
            ScreenKind::Setup => self.handle_setup_key(key).await,
            ScreenKind::Ready => { if key.name == "enter" { self.screen = ScreenKind::Launch; } Ok(()) }
            ScreenKind::Launch => self.handle_launch_key(key).await,
            ScreenKind::Main => self.handle_main_key(key).await,
        }
    }
    fn handle_approval_key(&mut self, key: &TuiKey) {
        let n = 4usize;
        match key.name.as_str() {
            "up" | "k" => { if let Some(p) = self.approvals.front_mut() { p.index = p.index.saturating_sub(1); } }
            "down" | "j" | "tab" => { if let Some(p) = self.approvals.front_mut() { p.index = (p.index + 1).min(n.saturating_sub(1)); } }
            "enter" => { let idx = self.approvals.front().map(|p| p.index).unwrap_or(3); self.resolve_approval(idx); }
            "escape" => self.resolve_approval(3),
            "char" => {
                match key.text.as_deref() {
                    Some("y") | Some("Y") => self.resolve_approval(0),
                    Some("e") | Some("E") => self.resolve_approval(1),
                    Some("a") | Some("A") => self.resolve_approval(2),
                    Some("n") | Some("N") | Some("d") | Some("D") => self.resolve_approval(3),
                    _ => {}
                }
            }
            _ => {}
        }
        self.force_redraw = true;
    }
    fn resolve_approval(&mut self, choice: usize) {
        let Some(p) = self.approvals.pop_front() else { return; };
        let decision = match choice { 0 => ApprovalDecision::AllowOnce, 1 => ApprovalDecision::AllowExact, 2 => ApprovalDecision::AllowSession, _ => ApprovalDecision::Deny };
        if let Some(tx) = self.approval_senders.lock().unwrap().remove(&p.id) { let _ = tx.send(decision); }
    }
    async fn handle_update_prompt_key(&mut self, key: &TuiKey) -> Result<()> {
        if key.name == "escape" || key.name == "n" || (key.name == "char" && key.text.as_deref() == Some("n")) { self.update_prompt = None; self.force_redraw = true; return Ok(()); }
        if key.name == "enter" || key.name == "y" || (key.name == "char" && key.text.as_deref() == Some("y")) {
            match crate::update::perform_update().await {
                Ok(msg) => { self.toast(&msg, "success"); self.update_prompt = None; }
                Err(e) => { self.toast(&format!("Update failed: {}", e.message), "error"); }
            }
            self.force_redraw = true;
        }
        Ok(())
    }
    pub fn set_update_available(&mut self, info: UpdateInfo) { if info.update_available { self.update_prompt = Some(info); self.force_redraw = true; } }

    async fn handle_trust_key(&mut self, key: TuiKey) -> Result<()> {
        match key.name.as_str() {
            "up" | "k" => self.onboarding.trust_index = 0,
            "down" | "j" | "tab" => self.onboarding.trust_index = 1,
            "enter" => {
                if self.onboarding.trust_index == 0 { self.host.trust_current_workspace().await?; self.toast("Workspace trusted", "success"); }
                if self.needs_setup() { self.prepare_setup_from_config(); self.screen = ScreenKind::Setup; }
                else if self.init_opts.skip_launch { self.enter_main().await?; }
                else { self.screen = ScreenKind::Launch; }
            }
            _ => {}
        }
        Ok(())
    }
    async fn handle_setup_key(&mut self, key: TuiKey) -> Result<()> {
        if self.onboarding.setup_step == "connect" {
            match key.name.as_str() {
                "up" => self.onboarding.connect_index = self.onboarding.connect_index.saturating_sub(1),
                "down" => self.onboarding.connect_index = (self.onboarding.connect_index + 1).min(2),
                "left" | "right" => { if self.onboarding.connect_index == 0 { self.setup_cycle_provider(if key.name == "right" { 1 } else { -1 }); } else { self.edit_setup_field(&key); } }
                "paste" => { self.onboarding.error = None; self.edit_setup_field(&key); }
                "backspace" => { self.onboarding.error = None; let _ = key; self.edit_setup_field(&TuiKey::backspace()); }
                "char" => { self.onboarding.error = None; self.edit_setup_field(&key); }
                "enter" => {
                    if self.onboarding.connect_index == 0 { self.setup_cycle_provider(1); }
                    else { self.onboarding.error = None; self.submit_setup_connect().await; }
                }
                _ => {}
            }
        } else {
            let len = self.onboarding.models.len();
            match key.name.as_str() {
                "up" => { self.onboarding.model_index = self.onboarding.model_index.saturating_sub(1); }
                "down" => { if len > 0 { self.onboarding.model_index = (self.onboarding.model_index + 1).min(len - 1); } }
                "char" if matches!(key.text.as_deref(), Some("k") | Some("K")) => { self.onboarding.model_index = self.onboarding.model_index.saturating_sub(1); }
                "char" if matches!(key.text.as_deref(), Some("j") | Some("J")) => { if len > 0 { self.onboarding.model_index = (self.onboarding.model_index + 1).min(len - 1); } }
                "home" => { self.onboarding.model_index = 0; }
                "end" => { self.onboarding.model_index = len.saturating_sub(1); }
                "pgup" => { self.onboarding.model_index = self.onboarding.model_index.saturating_sub(8); }
                "pgdn" => { if len > 0 { self.onboarding.model_index = (self.onboarding.model_index + 8).min(len - 1); } }
                "char" if matches!(key.text.as_deref(), Some(" ")) || key.name == "space" => {
                    if let Some(m) = self.onboarding.models.get(self.onboarding.model_index).cloned() { if !self.onboarding.selected.remove(&m) { self.onboarding.selected.insert(m); } }
                }
                "char" if matches!(key.text.as_deref(), Some("a") | Some("A")) => {
                    self.onboarding.selected = self.onboarding.models.iter().cloned().collect();
                }
                "char" if matches!(key.text.as_deref(), Some("n") | Some("N")) => {
                    self.onboarding.selected.clear();
                }
                "char" if matches!(key.text.as_deref(), Some("i") | Some("I")) => {
                    let all: BTreeSet<String> = self.onboarding.models.iter().cloned().collect();
                    let old = self.onboarding.selected.clone();
                    self.onboarding.selected = all.difference(&old).cloned().collect();
                }
                "enter" => { self.submit_setup_models().await?; }
                "escape" => { self.onboarding.setup_step = "connect".into(); self.onboarding.error = None; }
                _ => {}
            }
        }
        self.force_redraw = true;
        Ok(())
    }
    fn edit_setup_field(&mut self, key: &TuiKey) {
        let field = self.onboarding.connect_index;
        if field == 1 {
            match key.name.as_str() {
                "char" | "paste" => if let Some(t) = &key.text { self.onboarding.base_url.push_str(t); },
                "backspace" => { self.onboarding.base_url.pop(); }
                _ => {}
            }
        } else if field == 2 {
            match key.name.as_str() {
                "char" | "paste" => if let Some(t) = &key.text { self.onboarding.api_key.push_str(t); },
                "backspace" => { self.onboarding.api_key.pop(); }
                _ => {}
            }
        }
    }
    pub async fn submit_setup_connect(&mut self) {
        let ob = &mut self.onboarding;
        let base = ob.base_url.trim().trim_end_matches('/').to_string();
        if url::Url::parse(&base).map(|u| !matches!(u.scheme(), "http" | "https")).unwrap_or(true) {
            ob.error = Some("Enter a valid http(s) base URL".into()); return;
        }
        if !is_local_base_url(&base) && ob.api_key.trim().is_empty() {
            // allow environment keys if present
            let kind_env = provider_kind_key_env(&ob.provider_kind);
            let has_env = std::env::var(kind_env).map(|v| !v.trim().is_empty()).unwrap_or(false) || std::env::var("HARDEEP_API_KEY").map(|v| !v.trim().is_empty()).unwrap_or(false);
            if !has_env { ob.error = Some("Enter the API key for this endpoint".into()); return; }
        }
        let kind = ob.provider_kind.clone(); let key = ob.api_key.clone();
        ob.fetching = true;
        let result = self.host.discover_provider_connection(&kind, &base, &key).await;
        let ob = &mut self.onboarding;
        ob.fetching = false;
        match result {
            Ok(disc) => {
                ob.resolved_kind = Some(disc.kind.clone());
                ob.provider_id = Some(derive_provider_id(&base, &disc.kind, &self.host.config().providers));
                ob.base_url = base;
                let total = disc.models.len();
                let ids = deepseek_models(disc.models.clone());
                if ids.is_empty() {
                    ob.error = Some(format!("No DeepSeek models found at this endpoint ({total} models returned)"));
                    return;
                }
                ob.models = ids;
                ob.selected = ob.models.iter().cloned().collect();
                ob.model_index = 0; ob.setup_step = "models".into(); ob.error = None;
            }
            Err(e) => { ob.error = Some(e.message); }
        }
    }
    pub async fn submit_setup_models(&mut self) -> Result<()> {
        let ob = self.onboarding.clone();
        if ob.models.is_empty() { self.onboarding.error = Some("No models were discovered. Check the endpoint and API key.".into()); return Ok(()); }
        let mut chosen: Vec<String> = ob.models.iter().filter(|m| ob.selected.contains(*m)).cloned().collect();
        if chosen.is_empty() { self.onboarding.error = Some("Select at least one model.".into()); return Ok(()); }
        let default = chosen[0].clone();
        let provider_id = ob.provider_id.clone().unwrap_or_else(|| derive_provider_id(&ob.base_url, ob.resolved_kind.as_deref().unwrap_or(&ob.provider_kind), &self.host.config().providers));
        let kind = ob.resolved_kind.clone().unwrap_or_else(|| ob.provider_kind.clone());
        let res = self.host.save_setup(&provider_id, &kind, &ob.base_url, &ob.api_key, &chosen, Some(&default), None, None, None).await;
        match res {
            Ok(sel) => { self.selection = Some(sel); self.onboarding.error = None; self.screen = ScreenKind::Ready; self.force_redraw = true; }
            Err(e) => self.onboarding.error = Some(e.message),
        }
        Ok(())
    }
    async fn handle_launch_key(&mut self, key: TuiKey) -> Result<()> {
        if self.popup.is_some() {
            match key.name.as_str() {
                "up" => { if let Some(p) = &mut self.popup { p.index = p.index.saturating_sub(1); } return Ok(()); }
                "down" => { if let Some(p) = &mut self.popup { p.index = (p.index + 1).min(p.matches.len().saturating_sub(1)); } return Ok(()); }
                "escape" => { self.popup = None; return Ok(()); }
                "tab" => { if !key.shift { if let Some(p) = &self.popup { if let Some(m) = p.matches.get(p.index) { self.input = format!("/{} ", m.name); self.cursor = self.input.chars().count(); self.popup = None; } } return Ok(()); } }
                "enter" => {
                    if let Some(p) = &self.popup {
                        if let Some(m) = p.matches.get(p.index).cloned() {
                            if !self.input.contains(char::is_whitespace) && !self.input.trim().eq_ignore_ascii_case(&format!("/{}", m.name)) {
                                self.input = format!("/{} ", m.name); self.cursor = self.input.chars().count(); self.popup = None; return Ok(());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        match key.name.as_str() {
            "char" | "paste" => if let Some(t) = &key.text { self.insert_input(t); },
            "backspace" => self.delete_before_cursor(),
            "delete" => self.delete_at_cursor(),
            "left" => { self.cursor = self.cursor.saturating_sub(1); self.update_popup(); }
            "right" => { self.cursor = (self.cursor + 1).min(self.input.chars().count()); self.update_popup(); }
            "home" => self.cursor = 0,
            "end" => self.cursor = self.input.chars().count(),
            "enter" => {
                let text = self.input.trim().to_string();
                self.input.clear(); self.cursor = 0; self.popup = None; self.history_index = None;
                if text.starts_with('/') {
                    self.handle_slash(&text).await?;
                    self.force_redraw = true;
                    return Ok(());
                }
                self.enter_main().await?;
                if !text.is_empty() { self.spawn_turn(text); }
            }
            "tab" if key.shift => { /* Shift+Tab on launch just updates hint mode via cycle */ self.toast("Shift+Tab cycles mode inside a session", "muted"); }
            _ => {}
        }
        Ok(())
    }
    async fn handle_main_key(&mut self, key: TuiKey) -> Result<()> {
        // Ctrl shortcuts first
        if key.ctrl {
            match key.name.as_str() {
                "n" => { self.cmd_new().await?; return Ok(()); }
                "k" => { self.open_sessions_overlay(); return Ok(()); }
                "p" => { self.open_model_overlay(); return Ok(()); }
                "g" => { self.open_context_overlay().await; return Ok(()); }
                "y" => { self.cycle_theme(None); return Ok(()); }
                "l" => { self.clear_input(); return Ok(()); }
                _ => {}
            }
        }
        if self.popup.is_some() {
            match key.name.as_str() {
                "up" => { if let Some(p) = &mut self.popup { p.index = p.index.saturating_sub(1); } return Ok(()); }
                "down" => { if let Some(p) = &mut self.popup { p.index = (p.index + 1).min(p.matches.len().saturating_sub(1)); } return Ok(()); }
                "escape" => { self.popup = None; return Ok(()); }
                "tab" => { if !key.shift { if let Some(p) = &self.popup { if let Some(m) = p.matches.get(p.index) { self.input = format!("/{} ", m.name); self.cursor = self.input.chars().count(); self.popup = None; } } return Ok(()); } }
                "enter" => {
                    if let Some(p) = &self.popup {
                        if let Some(m) = p.matches.get(p.index).cloned() {
                            if !self.input.contains(char::is_whitespace) && !self.input.trim().eq_ignore_ascii_case(&format!("/{}", m.name)) {
                                self.input = format!("/{}{}", m.name, if m.args.starts_with('[') || m.args.is_empty() || m.args.starts_with('<') { " " } else { " " });
                                self.cursor = self.input.chars().count(); self.popup = None; return Ok(());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        match key.name.as_str() {
            "char" | "paste" => if let Some(t) = &key.text { self.insert_input(t); },
            "backspace" => self.delete_before_cursor(),
            "delete" => self.delete_at_cursor(),
            "left" => { self.cursor = self.cursor.saturating_sub(1); self.update_popup(); }
            "right" => { self.cursor = (self.cursor + 1).min(self.input.chars().count()); self.update_popup(); }
            "home" => self.cursor = 0,
            "end" => self.cursor = self.input.chars().count(),
            "up" => {
                if self.input.is_empty() && !self.input_history.is_empty() { let idx = self.history_index.map(|i| i.saturating_sub(1)).unwrap_or(self.input_history.len() - 1); self.history_index = Some(idx); self.input = self.input_history[idx].clone(); self.cursor = self.input.chars().count(); self.update_popup(); }
                else if self.popup.is_some() { if let Some(p) = &mut self.popup { p.index = p.index.saturating_sub(1); } }
                else { let m = self.measured_max_scroll.get().max(self.max_scroll); self.scroll = (self.scroll + 1).min(m); }
            }
            "down" => {
                if let Some(idx) = self.history_index { if idx + 1 < self.input_history.len() { self.history_index = Some(idx + 1); self.input = self.input_history[idx + 1].clone(); self.cursor = self.input.chars().count(); } else { self.history_index = None; self.input.clear(); self.cursor = 0; } self.update_popup(); }
                else if self.popup.is_some() { if let Some(p) = &mut self.popup { p.index = (p.index + 1).min(p.matches.len().saturating_sub(1)); } }
                else { self.scroll = self.scroll.saturating_sub(1); }
            }
            "pgup" => { let m = self.measured_max_scroll.get().max(self.max_scroll); self.scroll = (self.scroll + 10).min(m); }
            "pgdn" => self.scroll = self.scroll.saturating_sub(10),
            "tab" => {
                if key.shift {
                    let next = cycle_mode(&self.mode, false);
                    if let Err(e) = self.host.set_mode(self.runtime.as_ref(), &next).await { self.toast(&e.message, "error"); }
                    else { self.mode = next.clone(); self.toast(&format!("mode: {next}"), "accent"); }
                } // plain Tab is not a mode key
            }
            "escape" => {
                if self.running { if let Some(flag) = &self.cancel_flag { flag.store(true, Ordering::SeqCst); } self.toast("cancelling…", "warning"); }
                else if !self.input.is_empty() { self.clear_input(); }
                else { self.scroll = 0; }
            }
            "enter" => {
                let line = self.input.trim().to_string();
                self.input.clear(); self.cursor = 0; self.popup = None; self.history_index = None;
                if line.is_empty() { return Ok(()); }
                self.input_history.push(line.clone());
                if line.starts_with('/') { self.handle_slash(&line).await?; }
                else if self.running {
                    let sent = self.runtime_id.as_deref().map(|sid| self.host.steer(sid, &line).is_ok()).unwrap_or(false);
                    self.queue.push(line.clone());
                    if sent { self.toast("queued as steering (delivered after current tool)", "muted"); }
                    else { self.toast("queued for the next turn", "muted"); }
                }
                else { self.spawn_turn(line); }
            }
            _ => {}
        }
        Ok(())
    }
    pub fn handle_scroll(&mut self, delta: i32) {
        if let Some(Overlay::Sessions { index, entries, mode: SessionMode::List, .. }) = &mut self.overlay {
            if delta > 0 { *index = index.saturating_sub(1); } else { *index = (*index + 1).min(entries.len().saturating_sub(1)); }
            self.force_redraw = true; return;
        }
        if let Some(Overlay::Model { index, entries, .. }) = &mut self.overlay {
            if delta > 0 { *index = index.saturating_sub(1); } else { *index = (*index + 1).min(entries.len().saturating_sub(1)); }
            self.force_redraw = true; return;
        }
        if let Some(Overlay::Tree { index, entries }) = &mut self.overlay {
            if delta > 0 { *index = index.saturating_sub(1); } else { *index = (*index + 1).min(entries.len().saturating_sub(1)); }
            self.force_redraw = true; return;
        }
        let cols = self.cols; let rows = self.rows;
        if let Some(Overlay::Text { title, lines, scroll }) = &mut self.overlay {
            let wrapped = overlay_wrapped_lines(title, lines, popup_text_width(cols, 100));
            let max = wrapped.len().saturating_sub(overlay_text_rows(title, lines, cols, rows));
            if delta > 0 { *scroll = scroll.saturating_sub(delta as usize); } else { *scroll = (*scroll + (-delta) as usize).min(max); }
            self.force_redraw = true; return;
        }

        if let Some(Overlay::Help { scroll }) = &mut self.overlay {
            let help = help_lines();
            let wrapped = wrap_popup_lines(&help, popup_text_width(cols, 96));
            let max = wrapped.len().saturating_sub(popup_text_rows(rows));
            if delta > 0 { *scroll = scroll.saturating_sub(delta as usize); } else { *scroll = (*scroll + (-delta) as usize).min(max); }
            self.force_redraw = true; return;
        }
        let step = 3usize;
        let max_scroll = self.measured_max_scroll.get().max(self.max_scroll);
        self.max_scroll = max_scroll;
        if delta > 0 { self.scroll = (self.scroll + step).min(max_scroll); } else { self.scroll = self.scroll.saturating_sub((-delta) as usize * step); }
        self.force_redraw = true;
    }
    fn estimated_transcript_height(&self) -> usize {
        let input_lines = wrap_input_lines(&self.input.replace('\t', "  "), input_wrap_width(self.cols.saturating_sub(8).max(1))).len();
        let vis = input_lines.clamp(1, INPUT_MAX_ROWS);
        let comp_top = self.rows.saturating_sub(2 + vis);
        let popup_h = if self.popup.is_some() { self.popup.as_ref().map(|p| p.matches.len().min(6) + 2).unwrap_or(0) } else { 0 };
        comp_top.saturating_sub(popup_h + 2).saturating_sub(2).max(1)
    }
    pub fn new_session_button_x(&self, width: usize) -> usize {
        let button = " + New session "; let btn_w = string_width(button);
        let brand_w = string_width("◉ HAR⋆DEEP") + 2; let target_x = brand_w + 2;
        let mut bx = width.saturating_sub(2 + btn_w); if bx < target_x + 4 { bx = target_x + 4; }
        bx
    }
    pub fn tree_button_x(&self, width: usize) -> usize {
        let tree_w = string_width(" ☰ Tree ");
        self.new_session_button_x(width).saturating_sub(tree_w + 1).max(string_width("◉ HAR⋆DEEP") + 6)
    }
    pub fn launch_composer_rect(&self) -> (usize, usize, usize, usize) {
        let w = self.cols.max(20); let h = self.rows.max(6);
        let panel_w = (w.saturating_sub(8)).min(84).max(36); let px = (w.saturating_sub(panel_w)) / 2;
        let total = 9 + 1 + 1 + 1 + 5 + 1 + 1;
        let mut y = ((h.saturating_sub(total)) / 2).max(1);
        if w >= BIG_LOGO_WIDTH + 4 && h >= 24 { y += 10; } else { y += 2; }
        y += 2; // tagline row
        let box_y = y;
        let max_rows = h.saturating_sub(box_y + 5).clamp(1, INPUT_MAX_ROWS);
        let inner_w = panel_w.saturating_sub(4);
        let wrap_w = input_wrap_width(inner_w.saturating_sub(2));
        let box_h = 4 + input_view(&self.input, self.cursor, wrap_w, max_rows).lines.len();
        (px, box_y, panel_w, box_h)
    }
    pub async fn handle_mouse_click(&mut self, x: usize, y: usize) {
        if self.update_prompt.is_some() { return; }
        if self.overlay.is_some() {
            if let Some(idx) = self.tree_click_entry(x, y) {
                if let Some(Overlay::Tree { entries, .. }) = self.overlay.clone() {
                    if let Some(e) = entries.get(idx) { self.jump_to_block(e.block_index); }
                }
            }
            return;
        }
        if self.screen == ScreenKind::Launch {
            let (bx, by, bw, bh) = self.launch_composer_rect();
            let inside = x >= bx && x < bx + bw && y >= by && y < by + bh;
            self.composer_focused = inside;
            self.force_redraw = true;
            return;
        }
        if self.screen == ScreenKind::Main {
            let (mx0, main_w, _trans_top, _trans_h, comp_top) = self.transcript_metrics();
            let in_composer = x >= mx0 && x < mx0 + main_w && y >= comp_top && y < self.rows.saturating_sub(1);
            if in_composer {
                self.composer_focused = true;
                self.force_redraw = true;
                return;
            }
            if self.composer_focused { self.composer_focused = false; self.force_redraw = true; }
            if y == 0 {
                let tree_b = " ☰ Tree "; let tw = string_width(tree_b); let tx = self.tree_button_x(self.cols);
                if x >= tx && x < tx + tw { self.open_tree_overlay(); return; }
                let button = " + New session "; let bw = string_width(button); let bx = self.new_session_button_x(self.cols);
                if x >= bx && x < bx + bw { self.cmd_new().await.ok(); return; }
                if let Some((bx, by, bw, bh)) = self.new_session_hit { if x >= bx && x < bx + bw && y >= by && y < by + bh { self.cmd_new().await.ok(); return; } }
            }
            let (x0, main_w, trans_top, trans_h, _) = self.transcript_metrics();
            if x >= x0 && x < x0 + main_w && y >= trans_top && y < trans_top + trans_h {
                let (lines, _starts, hits) = self.build_transcript_layout(main_w);
                let total = lines.len(); let max_scroll = total.saturating_sub(trans_h);
                let scroll = self.scroll.min(max_scroll);
                let end = total.saturating_sub(scroll);
                let start = end.saturating_sub(trans_h);
                let line_idx = start + (y - trans_top);
                if let Some((_, target)) = hits.iter().find(|(l, _)| *l == line_idx).cloned() {
                    match target {
                        HitTarget::Tool(id) | HitTarget::Group(id) => {
                            if self.expanded_tools.contains(&id) { self.expanded_tools.remove(&id); } else { self.expanded_tools.insert(id); }
                        }
                        HitTarget::Thinking(bi) => {
                            let key = format!("thinking:{bi}");
                            if self.expanded_tools.contains(&key) { self.expanded_tools.remove(&key); } else { self.expanded_tools.insert(key); }
                        }
                    }
                    self.force_redraw = true;
                }
            }
        }
    }
    pub fn handle_mouse_event(&mut self, ev: MouseEvent) {
        match ev.kind {
            MouseEventKind::ScrollUp => self.handle_scroll(3),
            MouseEventKind::ScrollDown => self.handle_scroll(-3),
            MouseEventKind::Down(MouseButton::Left) => { self.pending_mouse_click = Some((ev.column as usize, ev.row as usize)); }
            _ => {}
        }
    }

    // ── commands / sessions / overlays ──────────────────────────────────
    pub async fn cmd_new(&mut self) -> Result<()> {
        if self.running { self.toast("Finish or cancel the current turn before creating a new session", "warning"); return Ok(()); }
        if self.host.selection().is_none() { self.toast("No provider/model configured — open /provider", "error"); return Ok(()); }
        match self.host.new_session(None).await {
            Ok(rt) => { self.attach_runtime(rt).await?; self.overlay = None; if self.screen == ScreenKind::Launch { self.screen = ScreenKind::Main; } self.toast("New session", "success"); }
            Err(e) => self.toast(&e.message, "error"),
        }
        Ok(())
    }
    pub fn open_tree_overlay(&mut self) {
        let flat = |s: &str| -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") };
        let mut entries = Vec::new();
        for (bi, b) in self.transcript.iter().enumerate() {
            // The conversation tree is a question index: user prompts only, no
            // assistant replies, tool calls, bash runs, notices or errors.
            if let Block::User { text, clock, images } = b {
                let meta = format!("{}{}", clock.as_ref().map(|c| format!(" · {c}")).unwrap_or_default(), if *images > 0 { format!(" · {images} image(s)") } else { String::new() });
                entries.push(TreeEntry { block_index: bi, depth: 0, label: "YOU".into(), preview: flat(text), meta });
            }
        }
        self.overlay = Some(Overlay::Tree { index: 0, entries });
        self.force_redraw = true;
    }
    fn tree_wrapped_lines(&self, entries: &[TreeEntry], cw: usize) -> Vec<Vec<String>> {
        entries.iter().map(|e| {
            let text = if e.depth == 0 {
                let mut t = format!("● {}", e.label);
                if !e.meta.is_empty() { t.push_str(&e.meta); }
                if !e.preview.is_empty() {
                    if e.meta.is_empty() { t.push_str("  "); } else { t.push_str(" — "); }
                    t.push_str(&e.preview);
                }
                t
            } else {
                format!("├─ {}{}", e.label, if e.preview.is_empty() { String::new() } else { format!("  {}", e.preview) })
            };
            // keep the tree rail visible on wrapped continuation lines
            let lines = wrap_popup_lines(&[text], cw.saturating_sub(2));
            lines.into_iter().enumerate().map(|(i, l)| if i == 0 { format!("{l}") } else { format!("   {l}") }).collect()
        }).collect()
    }
    fn tree_overlay_geom(&self, entries: &[TreeEntry]) -> (usize, usize, usize, usize, usize) {
        let w = (self.cols.saturating_sub(6)).min(100).max(52);
        let cw = w.saturating_sub(6);
        let wrapped = self.tree_wrapped_lines(entries, cw);
        let content_lines: usize = if wrapped.is_empty() { 1 } else { wrapped.iter().map(|l| l.len()).sum() };
        // Hug the wrapped questions: top border, one pad row, content, one spare
        // row, footer, bottom border = content + 5 rows.
        let max_h = self.rows.saturating_sub(2).max(6);
        let h = content_lines.saturating_add(5).max(6).min(max_h);
        let x = (self.cols.saturating_sub(w)) / 2; let y = (self.rows.saturating_sub(h)) / 2;
        (w, h, x, y, cw)
    }
    fn tree_visible_lines(&self, entries: &[TreeEntry], index: usize) -> Vec<(usize, String, bool)> {
        let (_w, h, _x, _y, cw) = self.tree_overlay_geom(entries);
        let wrapped = self.tree_wrapped_lines(entries, cw);
        let rows = h.saturating_sub(5).max(1);
        if wrapped.is_empty() { return Vec::new(); }
        let sel = index.min(wrapped.len().saturating_sub(1));
        let mut start = sel;
        let mut used = wrapped[start].len();
        while start > 0 { let ph = wrapped[start - 1].len(); if used + ph > rows { break; } used += ph; start -= 1; }
        let mut out = Vec::new(); let mut used = 0usize;
        for (i, lines) in wrapped.iter().enumerate().skip(start) {
            if used + lines.len() > rows { break; }
            for line in lines { out.push((i, line.clone(), i == index)); used += 1; }
        }
        out
    }
    pub fn tree_click_entry(&self, x: usize, y: usize) -> Option<usize> {
        let Some(Overlay::Tree { index, entries }) = &self.overlay else { return None; };
        let (w, _h, ox, oy, _cw) = self.tree_overlay_geom(entries);
        let cx = ox + 3; let cw = w.saturating_sub(6);
        if x < cx.saturating_sub(1) || x > cx + cw + 1 { return None; }
        let visible = self.tree_visible_lines(entries, *index);
        let row = y.checked_sub(oy + 2)?;
        visible.get(row).map(|(i, _, _)| *i)
    }
    pub fn jump_to_block(&mut self, block_index: usize) {
        let (_, main_w, _trans_top, trans_h, _) = self.transcript_metrics();
        let (lines, starts, _) = self.build_transcript_layout(main_w);
        let total = lines.len();
        let max_scroll = total.saturating_sub(trans_h);
        let target = starts.iter().find(|(bi, _)| *bi == block_index).map(|(_, l)| *l).unwrap_or(0);
        let end = (target.saturating_add(trans_h)).min(total).max(1);
        self.max_scroll = max_scroll;
        self.scroll = total.saturating_sub(end).min(max_scroll);
        self.overlay = None;
        self.force_redraw = true;
    }
    fn transcript_metrics(&self) -> (usize, usize, usize, usize, usize) {
        let h = self.rows.max(6); let w = self.cols.max(20);
        let x0 = 2usize; let main_w = w.saturating_sub(4).max(20);
        let input_display = self.input.replace('\t', "  ");
        let input_lines = wrap_input_lines(&input_display, input_wrap_width(main_w.saturating_sub(4)));
        let vis_count = input_lines.len().clamp(1, INPUT_MAX_ROWS);
        let comp_top = h.saturating_sub(2 + vis_count);
        let popup_h = if self.popup.is_some() { self.popup.as_ref().map(|p| p.matches.len().min(6) + 2).unwrap_or(0) } else { 0 };
        let trans_top = 2usize;
        let trans_h = comp_top.saturating_sub(popup_h + 2).saturating_sub(trans_top).max(1);
        (x0, main_w, trans_top, trans_h, comp_top)
    }
    pub fn open_sessions_overlay(&mut self) {
        let entries = self.host.store.list(false, Some(&self.host.cwd), None).unwrap_or_default();
        let idx = entries.iter().position(|m| Some(&m.id) == self.runtime_id.as_ref()).unwrap_or(0);
        self.overlay = Some(Overlay::Sessions { index: idx.min(entries.len().saturating_sub(1)), query: String::new(), mode: SessionMode::List, entries, message: None });
        self.force_redraw = true;
    }
    fn refresh_sessions_overlay(&mut self, query: &str) {
        let mut entries = self.host.store.list(false, Some(&self.host.cwd), None).unwrap_or_default();
        let q = query.to_lowercase();
        if !q.is_empty() { entries.retain(|m| m.title.to_lowercase().contains(&q) || m.id.to_lowercase().contains(&q) || m.model.to_lowercase().contains(&q)); }
        if let Some(Overlay::Sessions { entries: e, index, .. }) = &mut self.overlay { *e = entries; if *index >= e.len() { *index = e.len().saturating_sub(1); } }
    }
    pub fn open_model_overlay(&mut self) {
        let cfg = self.host.config();
        let all = enabled_model_entries(&cfg);
        let has_ds = all.iter().any(|(_, m, _)| m.to_lowercase().contains("deepseek"));
        let entries: Vec<(String, String)> = all.into_iter()
            .filter(|(_, m, _)| !has_ds || m.to_lowercase().contains("deepseek"))
            .map(|(p, m, _)| (p, m)).collect();
        let current = self.selection.as_ref().map(|s| (s.provider.clone(), s.model.clone()));
        let index = current.as_ref().and_then(|(p, m)| entries.iter().position(|e| e.0 == *p && e.1 == *m)).unwrap_or(0);
        let effort = self.selection.as_ref().map(|s| s.effort.clone()).unwrap_or_else(|| "off".into());
        let info_efforts = self.selection.as_ref().map(|s| s.info.efforts.clone()).unwrap_or_else(|| vec!["off".into()]);
        let effort_index = info_efforts.iter().position(|e| e == &effort).unwrap_or(0);
        self.overlay = Some(Overlay::Model { index, entries, effort, effort_index, message: None });
        self.force_redraw = true;
    }
    pub fn open_provider_overlay(&mut self) {
        let cfg = self.host.config(); let count = cfg.providers.len();
        let idx = cfg.providers.keys().position(|k| k == &cfg.provider).unwrap_or(0).min(count.saturating_sub(1));
        self.overlay = Some(Overlay::ProviderList { index: idx, message: None });
        self.force_redraw = true;
    }
    pub fn open_provider_edit_new(&mut self) {
        self.overlay = Some(Overlay::ProviderEdit { edit: ProviderEdit { id: None, kind: "auto".into(), base_url: String::new(), api_key: String::new(), models: vec![], field: 0, message: None }, message: None });
        self.force_redraw = true;
    }
    pub fn open_provider_edit_existing(&mut self, id: &str) {
        let cfg = self.host.config();
        if let Some(p) = cfg.providers.get(id) {
            self.overlay = Some(Overlay::ProviderEdit { edit: ProviderEdit { id: Some(id.into()), kind: p.kind.clone(), base_url: p.base_url.clone(), api_key: String::new(), models: p.models.clone(), field: 0, message: None }, message: None });
        }
    }
    pub async fn save_provider_edit(&mut self, edit: &ProviderEdit) -> Result<()> {
        let base = edit.base_url.trim().trim_end_matches('/').to_string();
        if url::Url::parse(&base).map(|u| !matches!(u.scheme(), "http" | "https")).unwrap_or(true) {
            if let Some(Overlay::ProviderEdit { edit, .. }) = &mut self.overlay { edit.message = Some("Enter a valid http(s) base URL".into()); }
            return Ok(());
        }
        if !PROVIDER_KINDS.contains(&edit.kind.as_str()) { if let Some(Overlay::ProviderEdit { edit, .. }) = &mut self.overlay { edit.message = Some("Invalid provider kind".into()); } return Ok(()); }
        let existing = self.host.config().providers.get(edit.id.as_deref().unwrap_or("")).cloned();
        let id = edit.id.clone().unwrap_or_else(|| derive_provider_id(&base, &edit.kind, &self.host.config().providers));
        let mut models = edit.models.clone();
        let mut resolved_kind = edit.kind.clone();
        if models.is_empty() {
            let key = if edit.api_key.is_empty() { self.host.resolve_key(&id) } else { edit.api_key.clone() };
            let disc = self.host.discover_provider_connection(&edit.kind, &base, &key).await;
            match disc {
                Ok(d) => {
                    resolved_kind = d.kind;
                    let total = d.models.len();
                    models = deepseek_models(d.models);
                    if models.is_empty() { if let Some(Overlay::ProviderEdit { edit, .. }) = &mut self.overlay { edit.message = Some(format!("No DeepSeek models fetched ({total} models returned)")); } return Ok(()); }
                }
                Err(e) => { if existing.is_some() { models = existing.as_ref().unwrap().models.clone(); } else { if let Some(Overlay::ProviderEdit { edit, .. }) = &mut self.overlay { edit.message = Some(format!("Fetch models failed: {}", e.message)); } return Ok(()); } }
            }
        }
        let api_key = if edit.api_key.is_empty() { None } else { Some(edit.api_key.as_str()) };
        let update_res = self.host.update_provider(&id, Some(&resolved_kind), None, Some(&base), api_key, false, Some(true), Some(models), None).await;
        match update_res {
            Ok(_) => {
                self.selection = self.host.selection();
                self.overlay = Some(Overlay::ProviderList { index: 0, message: Some(format!("saved {id}")) });
                self.force_redraw = true;
            }
            Err(e) => { if let Some(Overlay::ProviderEdit { edit, .. }) = &mut self.overlay { edit.message = Some(e.message); } }
        }
        Ok(())
    }
    async fn handle_overlay_key(&mut self, key: TuiKey, overlay: Overlay) -> Result<()> {
        match overlay {
            Overlay::ProviderList { mut index, .. } => {
                let cfg = self.host.config();
                let ids: Vec<String> = cfg.providers.keys().cloned().collect();
                match key.name.as_str() {
                    "escape" => { self.overlay = None; }
                    "up" => { if let Some(Overlay::ProviderList { index, .. }) = &mut self.overlay { *index = index.saturating_sub(1); } }
                    "down" => { if let Some(Overlay::ProviderList { index, .. }) = &mut self.overlay { *index = (*index + 1).min(ids.len().saturating_sub(1)); } }
                    "enter" => { if let Some(id) = ids.get(index) { let id = id.clone(); self.open_provider_edit_existing(&id); } }
                    "char" => match key.text.as_deref() {
                        Some("a") => self.open_provider_edit_new(),
                        Some("d") => { if let Some(id) = ids.get(index) { let id = id.clone(); self.overlay = Some(Overlay::ProviderConfirmDelete { id, index: 0 }); } }
                        Some("f") => {
                            if let Some(id) = ids.get(index) { let id = id.clone(); match self.host.fetch_provider_models(Some(&id), None, None, None).await {
                                Ok(all) => {
                                    let models = deepseek_models(all);
                                    let n = models.len();
                                    if n > 0 { let _ = self.host.update_provider(&id, None, None, None, None, false, None, Some(models), None).await; }
                                    if let Some(Overlay::ProviderList { message, .. }) = &mut self.overlay { *message = Some(format!("fetched {n} DeepSeek models for {id}")); }
                                }
                                Err(e) => { if let Some(Overlay::ProviderList { message, .. }) = &mut self.overlay { *message = Some(format!("fetch failed: {}", e.message)); } }
                            } }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            Overlay::ProviderEdit { mut edit, .. } => {
                if key.name == "escape" { self.overlay = None; return Ok(()); }
                match key.name.as_str() {
                    "up" => edit.field = edit.field.saturating_sub(1),
                    "down" => edit.field = (edit.field + 1).min(2),
                    "left" | "right" => { if edit.field == 0 { let idx = PROVIDER_KINDS.iter().position(|k| *k == edit.kind).unwrap_or(0) as i32; let len = PROVIDER_KINDS.len() as i32; let next = ((idx + if key.name == "right" { 1 } else { -1 } + len) % len) as usize; edit.kind = PROVIDER_KINDS[next].into(); } }
                    "char" | "paste" => {
                        if edit.field == 1 { if let Some(t) = &key.text { edit.base_url.push_str(t); } }
                        else if edit.field == 2 { if let Some(t) = &key.text { edit.api_key.push_str(t); } }
                    }
                    "backspace" => { if edit.field == 1 { edit.base_url.pop(); } else if edit.field == 2 { edit.api_key.pop(); } }
                    "enter" => { self.overlay = Some(Overlay::ProviderEdit { edit: edit.clone(), message: None }); self.save_provider_edit(&edit).await?; return Ok(()); }
                    _ => {}
                }
                self.overlay = Some(Overlay::ProviderEdit { edit, message: None });
            }
            Overlay::ProviderConfirmDelete { id, mut index } => {
                match key.name.as_str() {
                    "escape" => self.open_provider_overlay(),
                    "up" | "down" | "left" | "right" => { index = 1 - index; self.overlay = Some(Overlay::ProviderConfirmDelete { id: id.clone(), index }); }
                    "enter" => {
                        if index == 0 { self.open_provider_overlay(); }
                        else {
                            if let Err(e) = self.host.remove_provider(&id).await { self.toast(&e.message, "error"); }
                            self.selection = self.host.selection();
                            if let Some(rt) = self.runtime.clone() { let mut r = rt.lock().await; r.refresh_from_host(); self.selection = r.selection.clone(); }
                            self.open_provider_overlay();
                            if let Some(Overlay::ProviderList { message, .. }) = &mut self.overlay { *message = Some(format!("removed {id}")); }
                        }
                    }
                    _ => { self.overlay = Some(Overlay::ProviderConfirmDelete { id, index }); }
                }
            }
            Overlay::Model { mut index, entries, mut effort, mut effort_index, mut message } => {
                if key.name == "escape" { self.overlay = None; return Ok(()); }
                let entry = entries.get(index).cloned();
                let info = entry.as_ref().map(|(p, m)| infer_model_info(p, m, Some(&self.host.config())));
                match key.name.as_str() {
                    "up" => { index = index.saturating_sub(1); message = None; }
                    "down" => { index = (index + 1).min(entries.len().saturating_sub(1)); message = None; }
                    "home" => { index = 0; message = None; }
                    "end" => { index = entries.len().saturating_sub(1); message = None; }
                    "pgup" => { index = index.saturating_sub(8); message = None; }
                    "pgdn" => { index = (index + 8).min(entries.len().saturating_sub(1)); message = None; }
                    "char" if matches!(key.text.as_deref(), Some("k") | Some("K")) => { index = index.saturating_sub(1); message = None; }
                    "char" if matches!(key.text.as_deref(), Some("j") | Some("J")) => { index = (index + 1).min(entries.len().saturating_sub(1)); message = None; }
                    "char" if matches!(key.text.as_deref(), Some("e") | Some("E")) => {
                        if let Some(inf) = &info { if !inf.efforts.is_empty() { effort_index = (effort_index + 1) % inf.efforts.len(); effort = inf.efforts[effort_index].clone(); } }
                    }
                    "enter" => {
                        if let Some((provider, model)) = entry {
                            let chosen_effort = if let Some(inf) = &info { if inf.efforts.contains(&effort) { effort.clone() } else { inf.default_effort.clone() } } else { effort.clone() };
                            match self.host.set_model_config(&provider, &model, &chosen_effort) {
                                Ok(sel) => {
                                    self.selection = Some(sel.clone());
                                    if let Some(rt) = self.runtime.clone() { let mut r = rt.lock().await; let _ = r.set_model(Some(&provider), Some(&model), Some(&chosen_effort)).await; self.selection = r.selection.clone(); self.mode = r.mode.clone(); }
                                    self.overlay = None; self.force_redraw = true;
                                    return Ok(());
                                }
                                Err(e) => { message = Some(e.message); }
                            }
                        }
                    }
                    _ => {}
                }
                self.overlay = Some(Overlay::Model { index, entries, effort, effort_index, message });
            }
            Overlay::Sessions { mut index, mut query, mode, mut entries, message } => {
                match mode {
                    SessionMode::ConfirmDelete { id, title, mut choice } => {
                        match key.name.as_str() {
                            "escape" => { if let Some(Overlay::Sessions { mode, .. }) = &mut self.overlay { *mode = SessionMode::List; } }
                            "up" | "down" | "left" | "right" => { choice = 1 - choice; if let Some(Overlay::Sessions { mode, .. }) = &mut self.overlay { *mode = SessionMode::ConfirmDelete { id: id.clone(), title: title.clone(), choice }; } }
                            "enter" => {
                                if choice == 0 { if let Some(Overlay::Sessions { mode, .. }) = &mut self.overlay { *mode = SessionMode::List; } }
                                else {
                                    let deleting_current = self.runtime_id.as_deref() == Some(id.as_str());
                                    match self.host.store.delete(&id) {
                                        Ok(()) => {
                                            if deleting_current { self.runtime = None; self.runtime_id = None; self.transcript.clear(); self.ledger = None; }
                                            self.open_sessions_overlay();
                                            if let Some(Overlay::Sessions { message, .. }) = &mut self.overlay { *message = Some(format!("deleted {id}")); }
                                            if deleting_current { self.enter_main().await?; self.overlay = None; }
                                        }
                                        Err(e) => { self.toast(&e.message, "error"); }
                                    }
                                }
                            }
                            _ => {}
                        }
                        return Ok(());
                    }
                    SessionMode::Search => {
                        match key.name.as_str() {
                            "escape" | "enter" => { if let Some(Overlay::Sessions { mode, .. }) = &mut self.overlay { *mode = SessionMode::List; } }
                            "char" | "paste" => { if let Some(t) = &key.text { query.push_str(t); } self.refresh_sessions_overlay(&query); if let Some(Overlay::Sessions { query: q, .. }) = &mut self.overlay { *q = query.clone(); } }
                            "backspace" => { query.pop(); self.refresh_sessions_overlay(&query); if let Some(Overlay::Sessions { query: q, .. }) = &mut self.overlay { *q = query.clone(); } }
                            _ => { if let Some(Overlay::Sessions { query: q, mode, .. }) = &mut self.overlay { *q = query.clone(); *mode = SessionMode::Search; } }
                        }
                        if let Some(Overlay::Sessions { query: q, .. }) = &mut self.overlay { *q = query; }
                        return Ok(());
                    }
                    SessionMode::List => {}
                }
                let selected = entries.get(index).cloned();
                if key.name == "escape" { self.overlay = None; return Ok(()); }
                match key.name.as_str() {
                    "up" => index = index.saturating_sub(1),
                    "down" => index = (index + 1).min(entries.len().saturating_sub(1)),
                    "enter" => { if let Some(s) = selected { match self.host.resume_session(Some(&s.id), false).await { Ok(rt) => { self.attach_runtime(rt).await?; if self.screen == ScreenKind::Launch { self.screen = ScreenKind::Main; } self.overlay = None; self.toast(&format!("resumed {}", s.title), "success"); return Ok(()); }, Err(e) => self.toast(&e.message, "error") } } }
                    "char" => match key.text.as_deref() {
                        Some("/") => { self.overlay = Some(Overlay::Sessions { index, query, mode: SessionMode::Search, entries, message }); return Ok(()); }
                        Some("n") => { self.overlay = None; self.cmd_new().await?; return Ok(()); }
                        Some("d") => { if let Some(s) = selected { self.overlay = Some(Overlay::Sessions { index, query, mode: SessionMode::ConfirmDelete { id: s.id, title: s.title, choice: 0 }, entries, message }); return Ok(()); } }
                        Some("f") => { if let Some(s) = selected { match self.host.fork_runtime(&s.id).await { Ok(rt) => { self.attach_runtime(rt).await?; if self.screen == ScreenKind::Launch { self.screen = ScreenKind::Main; } self.overlay = None; self.toast("Forked session", "success"); return Ok(()); }, Err(e) => self.toast(&e.message, "error") } } }
                        Some("a") => { if let Some(s) = selected { if let Ok(mut full) = self.host.store.load(&s.id) { let _ = self.host.store.set_archived(&mut full, !s.archived); self.refresh_sessions_overlay(&query); return Ok(()); } } }
                        Some("k") => index = index.saturating_sub(1),
                        Some("j") => index = (index + 1).min(entries.len().saturating_sub(1)),
                        _ => {}
                    },
                    _ => {}
                }
                if matches!(self.overlay, Some(Overlay::Sessions { .. })) {
                    self.overlay = Some(Overlay::Sessions { index, query, mode: SessionMode::List, entries, message });
                }
            }
            Overlay::Tree { mut index, entries } => {
                if key.name == "escape" { self.overlay = None; return Ok(()); }
                let max = entries.len().saturating_sub(1);
                match key.name.as_str() {
                    "up" => index = index.saturating_sub(1),
                    "down" => index = (index + 1).min(max),
                    "home" => index = 0,
                    "end" => index = max,
                    "pgup" => index = index.saturating_sub(8),
                    "pgdn" => index = (index + 8).min(max),
                    "char" if matches!(key.text.as_deref(), Some("k") | Some("K")) => index = index.saturating_sub(1),
                    "char" if matches!(key.text.as_deref(), Some("j") | Some("J")) => index = (index + 1).min(max),
                    "enter" => { if let Some(e) = entries.get(index) { let bi = e.block_index; self.jump_to_block(bi); return Ok(()); } }
                    _ => {}
                }
                self.overlay = Some(Overlay::Tree { index, entries });
            }
            Overlay::Text { title, lines, mut scroll } => {
                if matches!(key.name.as_str(), "escape" | "enter") { self.overlay = None; return Ok(()); }
                let wrapped = overlay_wrapped_lines(&title, &lines, popup_text_width(self.cols, 100));
                let max = wrapped.len().saturating_sub(overlay_text_rows(&title, &lines, self.cols, self.rows));
                match key.name.as_str() {
                    "up" => scroll = scroll.saturating_sub(1),
                    "down" => scroll = (scroll + 1).min(max),
                    "pgup" => scroll = scroll.saturating_sub(8),
                    "pgdn" => scroll = (scroll + 8).min(max),
                    "home" => scroll = 0,
                    "end" => scroll = max,
                    "char" if matches!(key.text.as_deref(), Some("k") | Some("K")) => scroll = scroll.saturating_sub(1),
                    "char" if matches!(key.text.as_deref(), Some("j") | Some("J")) => scroll = (scroll + 1).min(max),
                    _ => {}
                }
                self.overlay = Some(Overlay::Text { title, lines, scroll });
            }
            Overlay::Help { mut scroll } => {
                if matches!(key.name.as_str(), "escape" | "enter") || (key.name == "char" && key.text.as_deref() == Some("?")) { self.overlay = None; return Ok(()); }
                let help = help_lines();
                let wrapped = wrap_popup_lines(&help, popup_text_width(self.cols, 96));
                let max = wrapped.len().saturating_sub(popup_text_rows(self.rows));
                match key.name.as_str() {
                    "up" => scroll = scroll.saturating_sub(1),
                    "down" => scroll = (scroll + 1).min(max),
                    "pgup" => scroll = scroll.saturating_sub(8),
                    "pgdn" => scroll = (scroll + 8).min(max),
                    "home" => scroll = 0,
                    "end" => scroll = max,
                    "char" if matches!(key.text.as_deref(), Some("k") | Some("K")) => scroll = scroll.saturating_sub(1),
                    "char" if matches!(key.text.as_deref(), Some("j") | Some("J")) => scroll = (scroll + 1).min(max),
                    _ => {}
                }
                self.overlay = Some(Overlay::Help { scroll });
            }
        }
        Ok(())
    }
    pub async fn cmd_new_from_overlay(&mut self) { self.overlay = None; let _ = self.cmd_new().await; }
    pub fn toggle_latest_thinking(&mut self) {
        let latest = self.transcript.iter().rposition(|b| matches!(b, Block::Assistant { reasoning, .. } if !reasoning.trim().is_empty()));
        if let Some(bi) = latest {
            let key = format!("thinking:{bi}");
            if self.expanded_tools.contains(&key) { self.expanded_tools.remove(&key); } else { self.expanded_tools.insert(key); }
            self.force_redraw = true;
        } else {
            self.toast("No thinking captured yet", "muted");
        }
    }
    pub fn cycle_theme(&mut self, name: Option<&str>) {
        let names: Vec<String> = self.themes.keys().cloned().collect();
        if let Some(n) = name { if self.themes.contains_key(n) { self.theme_name = n.to_string(); self.toast(&format!("theme: {n}"), "accent"); return; } self.toast(&format!("Unknown theme: {n}"), "error"); return; }
        let idx = names.iter().position(|n| n == &self.theme_name).unwrap_or(0);
        self.theme_name = names[(idx + 1) % names.len()].clone();
        let name = self.theme_name.clone();
        self.toast(&format!("theme: {name}"), "accent");
    }
    pub async fn open_context_overlay(&mut self) {
        let lines = if let Some(l) = &self.ledger { crate::commands::format_ledger_public(l).lines().map(String::from).collect() }
        else if let Some(rt) = self.runtime.clone() {
            let mut r = rt.lock().await;
            let system = r.spine_system.clone(); let msgs = r.messages(); let tools = r.tools.clone();
            let assembled = r.engine.build_provider_messages(&system, &msgs, &tools);
            self.ledger = Some(assembled.ledger.clone());
            crate::commands::format_ledger_public(&assembled.ledger).lines().map(String::from).collect()
        } else { vec!["No context ledger yet. Send a prompt first.".into()] };
        self.overlay = Some(Overlay::Text { title: "CONTEXT TIDE".into(), lines, scroll: 0 });
        self.force_redraw = true;
    }
    pub async fn handle_slash(&mut self, line: &str) -> Result<()> {
        let trimmed = line.trim().trim_start_matches('/');
        let (name, args) = match trimmed.split_once(char::is_whitespace) { Some((n, a)) => (n.to_lowercase(), a.trim().to_string()), None => (trimmed.to_lowercase(), String::new()) };
        match name.as_str() {
            "help" | "?" => { self.overlay = Some(Overlay::Help { scroll: 0 }); }
            "model" | "models" => self.open_model_overlay(),
            "provider" | "providers" => self.open_provider_overlay(),
            "mode" => {
                if args.is_empty() { let next = cycle_mode(&self.mode, false); if let Err(e) = self.host.set_mode(self.runtime.as_ref(), &next).await { self.toast(&e.message, "error"); } else { self.mode = next.clone(); self.toast(&format!("mode: {next}"), "accent"); } }
                else if MODES.contains(&args.as_str()) { match self.host.set_mode(self.runtime.as_ref(), &args).await { Ok(()) => { self.mode = args.clone(); self.toast(&format!("mode: {args}"), "accent"); }, Err(e) => self.toast(&e.message, "error") } }
                else { self.toast("mode must be plan|suggest|auto-edit|full-auto", "error"); }
            }
            "plan" => { let _ = self.host.set_mode(self.runtime.as_ref(), "plan").await; self.mode = "plan".into(); self.toast("mode: plan", "accent"); }
            "yolo" => { let _ = self.host.set_mode(self.runtime.as_ref(), "full-auto").await; self.mode = "full-auto".into(); self.toast("mode: full-auto", "accent"); }
            "context" | "tide" | "ledger" => self.open_context_overlay().await,
            "thinking" => { self.toggle_latest_thinking(); }
            "compact" => {
                if let Some(rt) = self.runtime.clone() {
                    match self.host.compact(&rt).await {
                        Ok(l) => {
                            let did = l.compacted;
                            self.ledger = Some(l);
                            self.transcript.push(Block::Divider { label: "compact".into() });
                            self.scroll = 0;
                            self.open_context_overlay().await;
                            if did {
                                self.toast("compacted session history", "success");
                                if let Some(Overlay::Text { title, lines, scroll }) = &mut self.overlay {
                                    *title = "CONTEXT TIDE · COMPACTED ✓".into();
                                    lines.insert(0, String::new());
                                    lines.insert(0, "✓ History compacted · checkpoint updated".into());
                                    *scroll = 0;
                                }
                            } else {
                                self.toast("Nothing to compact yet — the latest exchange is already the only thread to keep", "muted");
                            }
                        }
                        Err(e) => self.toast(&format!("Compact failed: {}", e.message), "error"),
                    }
                } else { self.toast("No active session", "error"); }
            }
            "sessions" | "resume" => self.open_sessions_overlay(),
            "tree" | "conversation" => self.open_tree_overlay(),
            "new" => self.cmd_new().await?,
            "fork" => { if let Some(id) = self.runtime_id.clone() { match self.host.fork_runtime(&id).await { Ok(rt) => { self.attach_runtime(rt).await?; self.toast("Forked session", "success"); }, Err(e) => self.toast(&e.message, "error") } } }
            "rename" => { if let Some(rt) = self.runtime.clone() { if args.is_empty() { self.toast("Usage: /rename <title>", "warning"); } else { let mut r = rt.lock().await; match self.host.store.rename(&mut r.session, &args) { Ok(t) => { self.title = t.clone(); r.meta.title = t.clone(); self.title_auto = false; self.toast(&format!("renamed: {t}"), "success"); }, Err(e) => self.toast(&e.message, "error") } } } }
            "archive" => { if let Some(rt) = self.runtime.clone() { let mut r = rt.lock().await; let _ = self.host.store.set_archived(&mut r.session, true); drop(r); self.toast("Archived session", "success"); if let Err(e) = self.cmd_new().await { self.toast(&e.message, "error"); } self.overlay = None; } }
            "delete" => { if let (Some(id), Some(title)) = (self.runtime_id.clone(), Some(self.title.clone())) { self.open_sessions_overlay(); if let Some(Overlay::Sessions { mode, .. }) = &mut self.overlay { *mode = SessionMode::ConfirmDelete { id, title, choice: 0 }; } } }
            "rewind" => {
                if let Some(rt) = self.runtime.clone() { let r = rt.lock().await; let turns = Host::rewind_list(&r); let lines: Vec<String> = if turns.is_empty() { vec!["No user turns to rewind.".into()] } else { turns.iter().map(|t| format!("--at {}  {}  removes {} message(s)  {}", t["index"], t["ts"].as_str().unwrap_or(""), t["removeMessages"], t["preview"].as_str().unwrap_or(""))).collect() }; self.overlay = Some(Overlay::Text { title: "REWIND".into(), lines, scroll: 0 }); }
            }
            "theme" => self.cycle_theme(if args.is_empty() { None } else { Some(args.trim()) }),
            "image" | "attach" => {
                if args.trim() == "clear" { self.attachments.clear(); self.toast("Images cleared", "muted"); }
                else if args.trim().is_empty() { self.toast("Usage: /image <path> | clear", "warning"); }
                else {
                    match resolve_inside_workspace(&self.host.cwd, args.trim(), true, "path") {
                        Ok(abs) => match std::fs::read(&abs) { Ok(buf) => match detect_image_mime(&buf, &abs.to_string_lossy()) {
                            Some(mime) => { self.attachments.push(format!("data:{mime};base64,{}", b64_encode(&buf))); self.toast(&format!("attached {} image(s)", self.attachments.len()), "success"); }
                            None => self.toast("Not a supported image", "error"),
                        }, Err(e) => self.toast(&format!("Cannot read image: {e}"), "error") },
                        Err(e) => self.toast(&e.message, "error"),
                    }
                }
            }
            "prompt" | "template" => {
                let ext = self.host.extensions();
                if args.is_empty() {
                    let lines: Vec<String> = if ext.prompts.is_empty() { vec!["No prompt templates found. Add Markdown files under ~/.hardeep/prompts or package prompts/.".into()] } else { ext.prompts.values().map(|p| format!("{:<20} {}{}", p.name, p.description, if p.argument_hint.is_empty() { String::new() } else { format!("  {}", p.argument_hint) })).collect() };
                    self.overlay = Some(Overlay::Text { title: "PROMPTS".into(), lines, scroll: 0 });
                } else {
                    let mut parts = args.splitn(2, char::is_whitespace); let pname = parts.next().unwrap_or(""); let rest = parts.next().unwrap_or("");
                    if let Some(rendered) = ext.render_prompt(pname, rest) { self.input = rendered; self.cursor = self.input.chars().count(); self.update_popup(); }
                    else { self.toast(&format!("Unknown prompt template: {pname}"), "error"); }
                }
            }
            "mcp" => {
                let status = self.host.mcp().status();
                let mut lines = Vec::new();
                if status.is_empty() { lines.push("No MCP servers configured.".into()); }
                for s in status { lines.push(format!("{} · {} · {} · {} tool(s) · {} resource(s){}", s["name"].as_str().unwrap_or(""), s["state"].as_str().unwrap_or(""), s["transport"].as_str().unwrap_or(""), s["tools"].as_array().map(|a| a.len()).unwrap_or(0), s["resources"].as_array().map(|a| a.len()).unwrap_or(0), s["error"].as_str().map(|e| format!(" · {e}")).unwrap_or_default())); }
                self.overlay = Some(Overlay::Text { title: "MCP".into(), lines, scroll: 0 });
            }
            "ext" | "extensions" => {
                let ext = self.host.extensions();
                let mut lines = vec![format!("packages ({}): {}", ext.packages.len(), ext.packages.iter().map(|p| format!("{}@{}", p["name"].as_str().unwrap_or(""), p["version"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", "))];
                lines.push(format!("extensions ({}): {}", ext.extension_files.len(), ext.extension_files.iter().map(|f| std::path::Path::new(f).file_name().and_then(|s| s.to_str()).unwrap_or(f).to_string()).collect::<Vec<_>>().join(", ")));
                lines.push(format!("prompts ({}): {}", ext.prompts.len(), ext.prompts.keys().cloned().collect::<Vec<_>>().join(", ")));
                lines.push(format!("themes ({}): {}", self.themes.keys().cloned().collect::<Vec<_>>().join(", "), ext.theme_names.join(", ")));
                for w in &ext.warnings { lines.push(format!("warning: {w}")); }
                self.overlay = Some(Overlay::Text { title: "EXTENSIONS".into(), lines, scroll: 0 });
            }
            "status" | "usage" => {
                let sel = self.selection.as_ref(); let l = self.ledger.as_ref(); let cfg = self.host.config();
                let lines = vec![
                    format!("session: {} · {}", self.runtime_id.as_deref().unwrap_or("(none)"), self.title),
                    format!("workspace: {} · {}", self.host.cwd.display(), if self.host.trusted() { "trusted" } else { "UNTRUSTED" }),
                    format!("route: {}", sel.map(|s| format!("{}/{} · {} · effort {}", s.provider, s.model, s.provider_kind, s.effort)).unwrap_or_else(|| "no provider configured".into())),
                    format!("mode: {} · theme: {} · tool pack: {}", self.mode, self.theme_name, cfg.tool_pack),
                    format!("context: {}", l.map(|l| format!("{}/{} tokens ({:.1}%) · watermark {}", l.used_tokens, l.usable, l.ratio * 100.0, l.watermark)).unwrap_or_else(|| "not measured yet".into())),
                    format!("approval rules: {}", cfg.approval.rules.len()),
                ];
                self.overlay = Some(Overlay::Text { title: "STATUS".into(), lines, scroll: 0 });
            }
            "remember" => { if args.is_empty() { self.toast("Usage: /remember <fact>", "warning"); } else { let scope = if self.host.trusted() { "project" } else { "user" }; match self.host.memory.add(&args, scope, &[], Some(&self.host.cwd), &self.host.home) { Ok(e) => self.toast(&format!("Remembered {} in {scope} memory", e.id), "success"), Err(e) => self.toast(&e.message, "error") } } }
            "memory" => { let entries = self.host.memory.list(Some(&self.host.cwd), &self.host.home, "", self.host.trusted()).unwrap_or_default(); let lines = if entries.is_empty() { vec!["Memory is empty.".into()] } else { entries.iter().map(|e| format!("[{}] ({}) {}", e.id, e.scope, e.content)).collect() }; self.overlay = Some(Overlay::Text { title: "MEMORY".into(), lines, scroll: 0 }); }
            "tasks" => { let tasks = self.host.tasks.list(None); let lines = if tasks.is_empty() { vec!["No background tasks.".into()] } else { tasks.iter().map(|t| format!("{} · {} · {} · {}", t.id, t.status, t.label, truncate_end(&self.host.tasks.output_of(&t.id), 120, "…"))).collect() }; self.overlay = Some(Overlay::Text { title: "TASKS".into(), lines, scroll: 0 }); }
            "agents" => { let all = self.host.store.list(true, Some(&self.host.cwd), None).unwrap_or_default(); let mut lines: Vec<String> = all.iter().filter(|m| m.parent_id.is_some()).map(|m| format!("{} · {} · {}", m.id, m.model, m.title)).collect(); if lines.is_empty() { lines.push("No subagent conversations in this workspace.".into()); } self.overlay = Some(Overlay::Text { title: "AGENTS".into(), lines, scroll: 0 }); }
            "workflows" => { let list = self.host.workflows.lock().unwrap().list(); let lines = if list.is_empty() { vec!["No workflows found.".into()] } else { list.iter().map(|w| format!("{:<14} {:<8} {} step(s)  {}", w.name, w.source, w.steps.len(), w.description)).collect() }; self.overlay = Some(Overlay::Text { title: "WORKFLOWS".into(), lines, scroll: 0 }); }
            "goal" => {
                if args.is_empty() {
                    if let Some(id) = self.runtime_id.as_deref() { let g = self.host.goals.get(id).unwrap_or(None); let lines = match g { Some(g) => vec![format!("Goal {} · {}", g.id, g.status), format!("objective: {}", g.objective), format!("turns: {} · tokens: {}", g.turns, g.tokens_used)], None => vec!["No goal for this session.".into()] }; self.overlay = Some(Overlay::Text { title: "GOAL".into(), lines, scroll: 0 }); } }
                else if let Some(id) = self.runtime_id.clone() { match self.host.goals.set(&id, &args, 0, Some(self.host.config().goals.max_auto_turns)) { Ok(g) => self.toast(&format!("goal set: {}", g.objective), "success"), Err(e) => self.toast(&e.message, "error") } }
            }
            "copy" => { let text = self.last_assistant_text(); if text.is_empty() { self.toast("No assistant answer to copy", "warning"); } else { let copied = copy_to_clipboard(&text); self.toast(if copied { "Copied last answer" } else { "Clipboard copy unavailable" }, if copied { "success" } else { "warning" }); } }
            "export" => { let path = if args.is_empty() { "hardeep-export.md".to_string() } else { args.clone() }; match resolve_inside_workspace(&self.host.cwd, &path, true, "path") { Ok(abs) => { let mut md = format!("# {}\n\n", self.title); for b in &self.transcript { match b { Block::User { text, .. } => md.push_str(&format!("## User\n\n{text}\n\n")), Block::Assistant { text, .. } => md.push_str(&format!("## Assistant\n\n{text}\n\n")), Block::Tool { name, output, .. } => md.push_str(&format!("### Tool {name}\n\n```\n{output}\n```\n\n")), Block::Notice { text, .. } => md.push_str(&format!("> {text}\n\n")), Block::Divider { label } => md.push_str(&format!("--- {label} ---\n\n")), Block::Error { message } => md.push_str(&format!("**Error:** {message}\n\n")) } } match std::fs::write(&abs, md) { Ok(()) => self.toast(&format!("Exported to {}", display_path(&abs, &self.host.cwd)), "success"), Err(e) => self.toast(&format!("Export failed: {e}"), "error") } }, Err(e) => self.toast(&e.message, "error") } }
            "trust" => { match self.host.trust_current_workspace().await { Ok(_) => self.toast("Workspace trusted", "success"), Err(e) => self.toast(&e.message, "error") } }
            "update" => { let info = crate::update::check_for_update().await; if info.update_available { self.update_prompt = Some(info); } else { self.toast(&info.message(), "muted"); } }
            "quit" | "exit" => { self.exited = true; self.exit_code = 0; }
            _ => {
                let ext = self.host.extensions();
                if let Some(p) = ext.prompts.get(&name) { let rendered = crate::runtime::render_prompt_template(&p.template, &args); self.input = rendered; self.cursor = self.input.chars().count(); self.update_popup(); }
                else { self.toast(&format!("Unknown command: /{name}"), "error"); }
            }
        }
        Ok(())
    }

    // ── rendering ───────────────────────────────────────────────────────
    pub fn snapshot(&self, width: usize, height: usize) -> Vec<String> { self.render_screen(width, height).to_lines() }
    pub fn snapshot_ansi(&self, width: usize, height: usize, mode: &str) -> String { self.render_screen(width, height).to_ansi(mode) }
    pub fn render_screen(&self, width: usize, height: usize) -> Screen {
        let mut screen = Screen::new(width, height, &self.theme());
        match self.screen {
            ScreenKind::Trust => self.render_trust(&mut screen),
            ScreenKind::Setup => self.render_setup(&mut screen),
            ScreenKind::Ready => self.render_ready(&mut screen),
            ScreenKind::Launch => self.render_launch(&mut screen),
            ScreenKind::Main => self.render_main(&mut screen),
        }
        if let Some(overlay) = &self.overlay {
            // Modal overlays get a clean opaque backdrop so transcript text,
            // selection bars and wide glyphs behind them cannot bleed through
            // or make the dialog look garbled.
            screen.dim_backdrop();
            self.render_overlay(&mut screen, overlay);
        }
        if let Some(info) = &self.update_prompt { self.render_update_prompt(&mut screen, info); }
        if let Some(p) = self.approvals.front() {
            screen.dim_backdrop();
            self.render_approval_prompt(&mut screen, p);
        }
        screen
    }
    fn render_approval_prompt(&self, screen: &mut Screen, p: &ApprovalPrompt) {
        let t = screen.theme.clone(); let w = (screen.width.saturating_sub(6)).min(76).max(44); let h = 16.min(screen.height.saturating_sub(2)).max(12);
        let x = (screen.width.saturating_sub(w)) / 2; let y = (screen.height.saturating_sub(h)) / 2;
        screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
        screen.draw_box(x, y, w, h, Style::new().fg(&t.amber).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(" APPROVAL REQUIRED "), Style::new().fg(&t.amber).bg(&t.overlay_bg).bold());
        let cx = x + 3; let cw = w.saturating_sub(6); let mut cy = y + 2;
        let head = format!("{} · risk {} · {}", p.tool, p.risk, p.reason);
        for line in wrap_text(&head, cw).into_iter().take(2) { if cy >= y + h - 8 { break; } screen.write(cx, cy, &line, Style::new().fg(&t.text_strong).bg(&t.overlay_bg).bold(), cw); cy += 1; }
        let target = format!("target: {}", if p.target.is_empty() { "—".to_string() } else { p.target.replace('\n', " ") });
        for line in wrap_text(&target, cw).into_iter().take(3) { if cy >= y + h - 8 { break; } screen.write(cx, cy, &line, Style::new().fg(&t.muted).bg(&t.overlay_bg), cw); cy += 1; }
        cy = cy.max(y + 6);
        let options = ["Allow once", "Allow exact (same command)", "Allow session (all calls to tool)", "Deny"];
        for (i, opt) in options.iter().enumerate() {
            let yy = cy + i;
            if yy >= y + h - 2 { break; }
            let selected = i == p.index;
            let bg = if selected { t.selection_bg.clone() } else { t.overlay_bg.clone() };
            if selected { screen.fill_rect(cx.saturating_sub(1), yy, cw + 2, 1, Style::new().bg(&bg)); }
            let text = format!("{} {} {}", if selected { "›" } else { " " }, if selected { "●" } else { "○" }, opt);
            screen.write(cx, yy, &truncate_width(&text, cw), Style::new().fg(if selected { &t.selection_fg } else { &t.text }).bg(&bg).bold(), cw);
        }
        screen.write(cx, y + h - 2, &truncate_width("↑↓ choose · Enter confirm · y allow once · a allow session · Esc deny", cw), Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
    }
    fn render_update_prompt(&self, screen: &mut Screen, info: &UpdateInfo) {
        let t = screen.theme.clone(); let w = (screen.width.saturating_sub(8)).min(64).max(30); let h = 8;
        let x = (screen.width.saturating_sub(w)) / 2; let y = (screen.height.saturating_sub(h)) / 2;
        screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
        screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(" UPDATE AVAILABLE "), Style::new().fg(&t.accent).bg(&t.overlay_bg).bold());
        let latest = info.latest.clone().unwrap_or_else(|| "latest".into());
        screen.write(x + 3, y + 2, &format!("HarDeep {} → {} is ready.", info.current, latest), Style::new().fg(&t.text_strong).bg(&t.overlay_bg).bold(), w - 6);
        screen.write(x + 3, y + 4, "Update now?  [y] Update   [n] Later", Style::new().fg(&t.accent2).bg(&t.overlay_bg), w - 6);
        screen.write(x + 3, y + 5, "Choose y to install the new version, n to keep this one.", Style::new().fg(&t.muted).bg(&t.overlay_bg), w - 6);
        screen.write(x + 3, y + h - 2, "Enter = update · Esc = not now", Style::new().fg(&t.faint).bg(&t.overlay_bg), w - 6);
    }
    fn render_trust(&self, screen: &mut Screen) {
        let t = screen.theme.clone(); let w = (screen.width.saturating_sub(6)).min(86).max(40); let h = (screen.height.saturating_sub(4)).min(26).max(18);
        let x = (screen.width.saturating_sub(w)) / 2; let y = (screen.height.saturating_sub(h)) / 2;
        screen.fill_rect(x, y, w, h, Style::new().bg(&t.panel));
        screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.panel), Style::new().fg(&t.text).bg(&t.panel), Some(" trust gate "), Style::new().fg(&t.accent).bg(&t.panel).bold());
        let cx = x + 3; let cw = w.saturating_sub(6);
        let mut cy = y + 2;
        screen.write(cx, cy, "  ◉  ", Style::new().fg(&t.amber).bg(&t.panel).bold(), cw);
        screen.write(cx + 12, cy, "H A R ⋆ D E E P", Style::new().fg(&t.accent).bg(&t.panel).bold(), cw.saturating_sub(12)); cy += 1;
        screen.write(cx + 12, cy, "a DeepSeek-native terminal harness", Style::new().fg(&t.muted).bg(&t.panel), cw.saturating_sub(12)); cy += 1;
        screen.write(cx + 12, cy, &format!("v{VERSION} · tide-staged context · MIT · Rust"), Style::new().fg(&t.faint).bg(&t.panel), cw.saturating_sub(12)); cy += 3;
        screen.write(cx, cy, &"─".repeat(cw), Style::new().fg(&t.border).bg(&t.panel), cw); cy += 1;
        let kv = |screen: &mut Screen, y: &mut usize, label: &str, value: &str| { screen.write(cx, *y, &pad_width(label, 10, "left"), Style::new().fg(&t.faint).bg(&t.panel), 10); screen.write(cx + 11, *y, &truncate_width(value, cw.saturating_sub(11)), Style::new().fg(&t.text).bg(&t.panel), cw.saturating_sub(11)); *y += 1; };
        kv(screen, &mut cy, "workspace", &self.host.cwd.to_string_lossy());
        kv(screen, &mut cy, "home", &self.host.home.to_string_lossy());
        cy += 1;
        for line in wrap_text("Trusting this folder lets HarDeep read project instructions (HARDEEP.md / AGENTS.md), preferences (theme, tool pack), skills and workflows from .hardeep. It never widens the read-only plan ceiling and never bypasses approval rules or the shell sandbox.", cw) {
            if cy >= y + h - 7 { break; }
            screen.write(cx, cy, &line, Style::new().fg(&t.muted).bg(&t.panel), cw); cy += 1;
        }
        let choice_y = (cy + 1).max(y + h - 6);
        for (i, (label, hint)) in [("Trust & continue", "loads project files"), ("Continue untrusted", "read-only plan mode")].iter().enumerate() {
            let selected = self.onboarding.trust_index == i;
            screen.write(cx.saturating_sub(1), choice_y + i, if selected { "›" } else { " " }, Style::new().fg(&t.accent).bg(if selected { &t.selection_bg } else { &t.panel }).bold(), 1);
            screen.write(cx + 1, choice_y + i, &pad_width(&format!("{label}  {hint}"), cw.saturating_sub(3), "left"), Style::new().fg(if selected { &t.selection_fg } else { &t.muted }).bg(if selected { &t.selection_bg } else { &t.panel }).bold(), cw.saturating_sub(3));
        }
        screen.write(cx, y + h - 2, &truncate_width("↑↓ choose · Enter confirm · Ctrl+C quit", cw), Style::new().fg(&t.faint).bg(&t.panel), cw);
    }
    fn render_setup(&self, screen: &mut Screen) {
        let t = screen.theme.clone(); let w = (screen.width.saturating_sub(6)).min(92).max(44); let h = (screen.height.saturating_sub(4)).min(30).max(20);
        let x = (screen.width.saturating_sub(w)) / 2; let y = (screen.height.saturating_sub(h)) / 2;
        screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
        screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(if self.onboarding.setup_step == "models" { " MODEL SELECTION · setup " } else { " PROVIDER CONNECT · setup " }), Style::new().fg(&t.accent).bg(&t.overlay_bg).bold());
        let cx = x + 3; let cw = w.saturating_sub(6); let mut cy = y + 2;
        let step_line = format!("{}1 connect{}  ───  {}2 models{}  ───  {}ready{}", if self.onboarding.setup_step == "connect" { "" } else { "" }, "", "", "", "", "");
        let _ = step_line;
        screen.write(cx, cy, "1 connect", Style::new().fg(if self.onboarding.setup_step == "connect" { &t.accent } else { &t.faint }).bg(&t.overlay_bg).bold(), 12);
        screen.write(cx + 10, cy, " ─── ", Style::new().fg(&t.border).bg(&t.overlay_bg), 8);
        screen.write(cx + 18, cy, "2 models", Style::new().fg(if self.onboarding.setup_step == "models" { &t.accent2 } else { &t.faint }).bg(&t.overlay_bg).bold(), 12);
        screen.write(cx + 28, cy, " ─── ready", Style::new().fg(&t.faint).bg(&t.overlay_bg), 14); cy += 2;
        if self.onboarding.setup_step == "connect" {
            for line in wrap_text("Connect any endpoint. Default kind is auto: Probe the URL — HarDeep detects the protocol. Keys stay in ~/.hardeep/auth.json (0600).", cw) { screen.write(cx, cy, &line, Style::new().fg(&t.muted).bg(&t.overlay_bg), cw); cy += 1; }
            cy += 1;
            let fields = [("provider", format!("‹ {} ›", provider_kind_label(&self.onboarding.provider_kind))), ("base url", self.onboarding.base_url.clone()), ("api key", if self.onboarding.api_key.is_empty() { String::new() } else { "•".repeat(self.onboarding.api_key.chars().count().min(60)) })];
            for (i, (label, value)) in fields.iter().enumerate() {
                let active = self.onboarding.connect_index == i;
                let bg = if active { t.panel_alt.clone() } else { t.overlay_bg.clone() };
                if active { screen.fill_rect(cx.saturating_sub(1), cy, cw + 2, 1, Style::new().bg(&bg)); }
                screen.write(cx, cy, &format!("{} {}", if active { "›" } else { " " }, pad_width(label, 9, "left")), Style::new().fg(if active { &t.accent } else { &t.muted }).bg(&bg).bold(), 12);
                let shown = if value.is_empty() && i > 0 { if i == 1 { "https://…".into() } else { "paste your API key".into() } } else { value.clone() };
                screen.write(cx + 13, cy, &truncate_width(&shown, cw.saturating_sub(14)), Style::new().fg(if value.is_empty() && i > 0 { &t.faint } else if active { &t.text_strong } else { &t.text }).bg(&bg).italic(), cw.saturating_sub(14));
                if active && i > 0 { let n = if i == 1 { self.onboarding.base_url.chars().count() } else { self.onboarding.api_key.chars().count().min(60) }; screen.write((cx + 13 + n).min(x + w - 3), cy, "▌", Style::new().fg(&t.accent).bg(&bg).bold(), 1); }
                cy += 1;
            }
            if let Some(err) = &self.onboarding.error { cy += 1; for line in wrap_text(&format!("! {err}"), cw) { screen.write(cx, cy, &line, Style::new().fg(&t.red).bg(&t.overlay_bg).bold(), cw); cy += 1; } }
            if self.onboarding.fetching { screen.write(cx, cy + 1, "probing endpoint…", Style::new().fg(&t.gold).bg(&t.overlay_bg), cw); }
            screen.write(cx, y + h - 2, &truncate_width("↑↓ field · ←→ kind · type to edit · Enter probe/continue · Ctrl+C quit", cw), Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
        } else {
            screen.write(cx, cy, &truncate_width(&format!("{} models found · {} selected — Space toggle · ↑↓/jk move · a all · n none", self.onboarding.models.len(), self.onboarding.selected.len()), cw), Style::new().fg(&t.muted).bg(&t.overlay_bg), cw); cy += 2;
            let max_rows = (h as isize - (cy - y) as isize - 5).max(1) as usize;
            let start = if self.onboarding.model_index >= max_rows { self.onboarding.model_index + 1 - max_rows } else { 0 };
            for (i, m) in self.onboarding.models.iter().enumerate().skip(start).take(max_rows) {
                let selected = self.onboarding.selected.contains(m);
                let active = i == self.onboarding.model_index;
                let bg = if active { t.panel_alt.clone() } else { t.overlay_bg.clone() };
                if active { screen.fill_rect(cx.saturating_sub(1), cy, cw + 2, 1, Style::new().bg(&bg)); }
                let mark = if selected { "[x]" } else { "[ ]" };
                screen.write(cx, cy, &format!("{} {mark} {m}", if active { "›" } else { " " }), Style::new().fg(if selected { &t.accent } else { &t.muted }).bg(&bg).bold(), cw);
                cy += 1;
            }
            if let Some(err) = &self.onboarding.error { screen.write(cx, y + h - 4, &truncate_width(&format!("! {err}"), cw), Style::new().fg(&t.red).bg(&t.overlay_bg).bold(), cw); }
            screen.write(cx, y + h - 2, &truncate_width("↑↓/jk move · Space toggle · a select all · n none · i invert · Enter save · Esc back", cw), Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
        }
    }
    fn render_ready(&self, screen: &mut Screen) {
        let t = screen.theme.clone(); let w = (screen.width.saturating_sub(8)).min(74).max(40); let h = 16;
        let x = (screen.width.saturating_sub(w)) / 2; let y = (screen.height.saturating_sub(h)) / 2;
        screen.fill_rect(x, y, w, h, Style::new().bg(&t.panel));
        screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.panel), Style::new().fg(&t.text).bg(&t.panel), Some(" READY "), Style::new().fg(&t.accent).bg(&t.panel).bold());
        let cx = x + 3; let cw = w.saturating_sub(6); let mut cy = y + 2;
        screen.write(cx, cy, "✓ Provider configured", Style::new().fg(&t.green).bg(&t.panel).bold(), cw); cy += 2;
        if let Some(sel) = &self.selection {
            screen.write(cx, cy, &truncate_width(&format!("route   {}/{}", sel.provider, sel.model), cw), Style::new().fg(&t.text_strong).bg(&t.panel).bold(), cw); cy += 1;
            screen.write(cx, cy, &truncate_width(&format!("kind    {} · effort {}", sel.provider_kind, sel.effort), cw), Style::new().fg(&t.muted).bg(&t.panel), cw); cy += 1;
            screen.write(cx, cy, &truncate_width(&format!("url     {}", sel.base_url), cw), Style::new().fg(&t.muted).bg(&t.panel), cw); cy += 1;
            screen.write(cx, cy, &format!("window  {} tokens", format_tokens(sel.info.context_window as f64)), Style::new().fg(&t.text).bg(&t.panel), cw); cy += 2;
        }
        screen.write(cx, cy, "Press Enter to open the launch screen. Your key is stored in auth.json (0600).", Style::new().fg(&t.muted).bg(&t.panel), cw);
        screen.write(cx, y + h - 2, "Enter continue · Ctrl+C quit", Style::new().fg(&t.faint).bg(&t.panel), cw);
    }
    fn draw_big_logo(&self, screen: &mut Screen, x: usize, y: usize, area_w: usize, theme: &Theme) {
        let rows = big_logo_rows(theme); let left = x + area_w.saturating_sub(BIG_LOGO_WIDTH) / 2;
        for (r, row) in rows.iter().enumerate() { let mut cx = left; for (text, style) in row { cx = screen.write(cx, y + r, text, style.clone(), BIG_LOGO_WIDTH.saturating_sub(cx.saturating_sub(left))); } }
    }
    fn render_launch(&self, screen: &mut Screen) {
        let t = screen.theme.clone(); let w = screen.width; let h = screen.height;
        screen.fill(Style::new().bg(&t.bg).fg(&t.text));
        let panel_w = (w.saturating_sub(8)).min(84).max(36); let px = (w.saturating_sub(panel_w)) / 2;
        let total = 9 + 1 + 1 + 1 + 5 + 1 + 1; // logo + tagline + info + spacer + box + hints + edges
        let mut y = ((h.saturating_sub(total)) / 2).max(1);
        if w >= BIG_LOGO_WIDTH + 4 && h >= 24 {
            self.draw_big_logo(screen, px, y, panel_w, &t); y += 10;
        } else {
            screen.write(px, y, "◉ HAR⋆DEEP", Style::new().fg(&t.accent).bg(&t.bg).bold(), panel_w); y += 2;
        }
        let tagline = format!("v{VERSION} · DeepSeek-native terminal harness · MIT");
        let tx = px + panel_w.saturating_sub(string_width(&tagline)) / 2;
        screen.write(tx, y, &tagline, Style::new().fg(&t.muted).bg(&t.bg), panel_w); y += 2;
        // input box
        let box_y = y; let inner_w = panel_w.saturating_sub(4);
        let max_rows = h.saturating_sub(box_y + 5).clamp(1, INPUT_MAX_ROWS);
        let wrap_w = input_wrap_width(inner_w.saturating_sub(2));
        let view = input_view(&self.input, self.cursor, wrap_w, max_rows);
        let box_h = 4 + view.lines.len();
        screen.draw_box(px, box_y, panel_w, box_h, Style::new().fg(&t.border_strong).bg(&t.panel), Style::new().fg(&t.text).bg(&t.panel), None, Style::new());
        let sel = self.selection.as_ref(); let route = match sel { Some(s) => format!("{}/{}", s.provider, s.model), None => "no provider configured".into() };
        let info = format!("Build · {route} · {} · {}", sel.map(|s| s.effort.as_str()).unwrap_or("—"), self.mode);
        screen.write(px + 2, box_y + 1, &truncate_width(&info, panel_w.saturating_sub(4)), Style::new().fg(&t.faint).bg(&t.panel), panel_w.saturating_sub(4));
        if self.input.is_empty() {
            screen.write(px + 5, box_y + 3, &truncate_width("Ask anything…  Describe a task or ask a question", inner_w.saturating_sub(2)), Style::new().fg(&t.faint).bg(&t.panel).italic(), inner_w.saturating_sub(2));
            if self.input_focused() {
                let anchor = (px + 3, box_y + 3);
                screen.cursor_anchor = Some(anchor);
                if self.input_blink_visible() { screen.cursor = Some(anchor); }
            }
        } else {
            for (i, line) in view.lines.iter().enumerate() {
                screen.write(px + 3, box_y + 3 + i, line, Style::new().fg(&t.text_strong).bg(&t.panel), inner_w.saturating_sub(2));
            }
            if self.input_focused() {
                let anchor = ((px + 3 + view.caret_col).min(px + panel_w - 2), box_y + 3 + view.caret_row);
                screen.cursor_anchor = Some(anchor);
                if self.input_blink_visible() { screen.cursor = Some(anchor); }
            }
        }
        y = box_y + box_h + 1;
        let hints = "Enter start · Shift+Tab mode · / commands · @ files · ^P model · ^K sessions";
        if y < h.saturating_sub(1) { screen.write(px + panel_w.saturating_sub(string_width(hints).min(panel_w)) / 2, y, &truncate_width(hints, panel_w), Style::new().fg(&t.muted).bg(&t.bg), panel_w); }
        // slash command popup above the home input box
        if let Some(popup) = &self.popup {
            if !popup.matches.is_empty() {
                let rows = popup.matches.len().min(6); let ph = rows + 2; let pw = panel_w.min(86);
                let py = box_y.saturating_sub(ph);
                if box_y >= ph {
                    screen.fill_rect(px, py, pw, ph, Style::new().bg(&t.panel));
                    screen.draw_box(px, py, pw, ph, Style::new().fg(&t.border_focus).bg(&t.panel), Style::new().fg(&t.text).bg(&t.panel), Some(" COMMANDS "), Style::new().fg(&t.accent).bg(&t.panel).bold());
                    let start = popup.index.saturating_sub(rows / 2).min(popup.matches.len().saturating_sub(rows));
                    for i in 0..rows {
                        let m = &popup.matches[start + i]; let selected = start + i == popup.index;
                        let bg = if selected { t.selection_bg.clone() } else { t.panel.clone() };
                        if selected { screen.fill_rect(px + 1, py + 1 + i, pw - 2, 1, Style::new().bg(&bg)); }
                        let text = format!(" /{} {}  {}", m.name, m.args, m.description);
                        screen.write(px + 2, py + 1 + i, &truncate_width(&text, pw.saturating_sub(4)), Style::new().fg(if selected { &t.selection_fg } else { &t.text }).bg(&bg).bold(), pw.saturating_sub(4));
                    }
                }
            }
        }
        // bottom edges
        let home_dir = std::env::var("HOME").unwrap_or_default();
        let cwd_text = compact_cwd(&self.host.cwd.to_string_lossy(), &home_dir, (w / 2).saturating_sub(4));
        screen.write(2, h.saturating_sub(1), &format!("⌂ {cwd_text}"), Style::new().fg(&t.faint).bg(&t.bg), w / 2);
        let ver = format!("v{VERSION} · abyss");
        screen.write(w.saturating_sub(string_width(&ver) + 2), h.saturating_sub(1), &ver, Style::new().fg(&t.faint).bg(&t.bg), string_width(&ver) + 2);
    }
    fn render_main(&self, screen: &mut Screen) {
        let t = screen.theme.clone(); let w = screen.width; let h = screen.height;
        if w < 20 || h < 6 { screen.write(0, 0, "terminal too small", Style::new().fg(&t.muted).bg(&t.bg), w); return; }
        // session bar
        screen.fill_rect(0, 0, w, 1, Style::new().bg(&t.panel));
        let mut x = 2;
        x = screen.write(x, 0, "◉ ", Style::new().fg(&t.accent2).bg(&t.panel).bold(), w);
        x = screen.write(x, 0, "HAR", Style::new().fg(&t.accent).bg(&t.panel).bold(), w);
        x = screen.write(x, 0, "⋆", Style::new().fg(&t.gold).bg(&t.panel).bold(), w);
        x = screen.write(x, 0, "DEEP", Style::new().fg(&t.accent).bg(&t.panel).bold(), w);
        x = screen.write(x, 0, "  ", Style::new().bg(&t.panel), w);
        let button = " + New session "; let btn_w = string_width(button); let btn_x = self.new_session_button_x(w);
        let tree_button = " ☰ Tree "; let tree_w = string_width(tree_button); let tree_x = btn_x.saturating_sub(tree_w + 1).max(x + 4);
        let title_room = tree_x.saturating_sub(x + 2).max(4);
        let title = if self.title_auto && self.title == "Untitled session" { "New session" } else if self.title.is_empty() { "New session" } else { &self.title };
        screen.write(x, 0, &truncate_width(title, title_room), Style::new().fg(&t.text_strong).bg(&t.panel).bold(), title_room);
        screen.fill_rect(tree_x, 0, tree_w, 1, Style::new().bg(&t.panel_alt));
        screen.write(tree_x, 0, tree_button, Style::new().fg(&t.accent).bg(&t.panel_alt).bold(), tree_w);
        screen.fill_rect(btn_x, 0, btn_w, 1, Style::new().bg(&t.panel_alt));
        screen.write(btn_x, 0, button, Style::new().fg(&t.text_strong).bg(&t.panel_alt).bold(), btn_w);
        screen.write(btn_x + 1, 0, "+", Style::new().fg(&t.accent2).bg(&t.panel_alt).bold(), 1);
        screen.write(0, 1, &"─".repeat(w), Style::new().fg(&t.border).bg(&t.bg), w);
        // layout
        let x0 = 2usize; let main_w = w.saturating_sub(4).max(20);
        let inner_w = main_w.saturating_sub(4);
        let wrap_w = input_wrap_width(inner_w);
        let view = input_view(&self.input, self.cursor, wrap_w, INPUT_MAX_ROWS);
        let vis_count = view.lines.len();
        let comp_top = h.saturating_sub(2 + vis_count);
        let popup_h = if self.popup.is_some() { self.popup.as_ref().map(|p| p.matches.len().min(6) + 2).unwrap_or(0) } else { 0 };
        let trans_top = 2usize; let trans_h = comp_top.saturating_sub(popup_h + 2).saturating_sub(trans_top).max(1);
        let runtime_sel = self.selection.clone();
        if self.transcript.is_empty() && self.streaming.is_none() {
            self.render_welcome(screen, x0, trans_top, main_w, comp_top.saturating_sub(trans_top).max(1));
        } else {
            self.refresh_layout_cache(main_w);
            let cache_ref = self.layout_cache.borrow();
            let cache = cache_ref.as_ref().unwrap();
            let stream_lines = self.build_streaming_lines(main_w);
            let c_len = cache.lines.len();
            let total = c_len + stream_lines.len();
            let max_scroll = total.saturating_sub(trans_h);
            self.measured_max_scroll.set(max_scroll);
            let scroll = self.scroll.min(max_scroll);
            let end = total.saturating_sub(scroll).min(total);
            let start = end.saturating_sub(trans_h);
            for (row, idx) in (start..end).enumerate() {
                if idx < c_len { let line = &cache.lines[idx]; let sy = trans_top + row; if sy >= trans_top + trans_h { break; } draw_transcript_line(screen, line, x0, sy, main_w); }
                else { let line = &stream_lines[idx - c_len]; let sy = trans_top + row; if sy >= trans_top + trans_h { break; } draw_transcript_line(screen, line, x0, sy, main_w); }
            }
            if start > 0 { let tag = format!(" ↑ {start} line{} · PgUp ", if start == 1 { "" } else { "s" }); let tw = string_width(&tag).min(main_w); screen.write(x0 + main_w - tw, trans_top, &truncate_width(&tag, main_w), Style::new().fg(&t.muted).bg(&t.panel_alt), tw); }
            if scroll > 0 { let tag = format!(" ↓ {} more · PgDn ", scroll); let tw = string_width(&tag).min(main_w); screen.write(x0 + main_w - tw, trans_top + trans_h.saturating_sub(1).max(1), &truncate_width(&tag, main_w), Style::new().fg(&t.muted).bg(&t.panel_alt), tw); }
        }
        // composer
        let box_y = comp_top + 1;
        screen.write(x0, comp_top, &"─".repeat(main_w), Style::new().fg(&t.border).bg(&t.bg), main_w);
        screen.fill_rect(x0, box_y, main_w, vis_count, Style::new().bg(&t.panel));
        let empty = self.input.is_empty();
        for i in 0..vis_count {
            let yy = box_y + i; let active_line = i == 0;
            screen.write(x0, yy, "▌", Style::new().fg(if active_line && self.overlay.is_none() { &t.accent } else { &t.border }).bg(&t.panel).bold(), 1);
            screen.write(x0 + main_w - 1, yy, "│", Style::new().fg(&t.border).bg(&t.panel), 1);
            if empty {
                let placeholder = if self.running { "Queue a follow-up for the next turn…" } else { "Ask anything… \"Fix a failing test or explain this codebase\"" };
                screen.write(x0 + 4, yy, &truncate_width(placeholder, inner_w.saturating_sub(1)), Style::new().fg(&t.faint).bg(&t.panel), inner_w.saturating_sub(1));
            } else if let Some(line) = view.lines.get(i) {
                screen.write(x0 + 3, yy, line, Style::new().fg(&t.text_strong).bg(&t.panel), inner_w);
            }
        }
        if self.input_focused() {
            let caret_x = (x0 + 3 + view.caret_col).min(x0 + main_w - 2);
            let anchor = (caret_x, box_y + view.caret_row);
            // Park the IME anchor even while the caret is blinking off, so
            // composition text never falls back to the bottom-right cell of
            // the last painted frame (which wraps it into an extra line).
            screen.cursor_anchor = Some(anchor);
            if self.input_blink_visible() { screen.cursor = Some(anchor); }
        }
        // status bar
        let hy = h - 1;
        screen.fill_rect(0, hy, w, 1, Style::new().bg(&t.panel));
        let mut left = vec![
            ("Shift+Tab ".to_string(), Style::new().fg(&t.accent2).bg(&t.panel).bold()),
            (self.mode.clone(), Style::new().fg(&mode_color(&t, self.mode.as_str())).bg(&t.panel).bold()),
        ];
        if self.running { left.push(("  · working…".into(), Style::new().fg(&t.gold).bg(&t.panel))); }
        if !self.attachments.is_empty() { left.push((format!("  · {} image(s)", self.attachments.len()), Style::new().fg(&t.accent2).bg(&t.panel))); }
        if self.running && !self.queue.is_empty() { left.push((format!("  · queue {}", self.queue.len()), Style::new().fg(&t.amber).bg(&t.panel))); }
        if let Some((msg, tone, _)) = &self.toast { let color = match tone.as_str() { "success" => &t.green, "error" => &t.red, "warning" => &t.amber, "muted" => &t.muted, _ => &t.accent }; left.push((format!("  ● {msg}"), Style::new().fg(color).bg(&t.panel))); }
        let left_w: usize = left.iter().map(|(s, _)| string_width(s)).sum();
        let used = self.ledger.as_ref().map(|l| l.used_tokens as f64).unwrap_or(0.0);
        let window = runtime_sel.as_ref().map(|s| s.info.context_window).filter(|v| *v > 0).or_else(|| self.ledger.as_ref().map(|l| l.window)).unwrap_or(0);
        let ratio = if window > 0 { (used / window as f64).clamp(0.0, 1.0) } else { 0.0 };
        let route = runtime_sel.as_ref().map(|s| format!("{}/{}", s.provider, s.model)).unwrap_or_else(|| "no provider".into());
        let effort = runtime_sel.as_ref().map(|s| s.effort.clone()).unwrap_or_else(|| "—".into());
        let right_max = w.saturating_sub(left_w + 2);
        let mut show_help = w >= 84;
        let mut bar_len = if w >= 130 { 14 } else if w >= 100 { 12 } else if w >= 80 { 10 } else { 6 };
        let ctx_width = |bl: usize| 4 + bl + 2 + 1 + 6; // "ctx [" + bar + "] " + "100.0%"
        if show_help && left_w + 2 + string_width(&route) + string_width(&effort) + ctx_width(bar_len) + 26 > w { show_help = false; }
        while bar_len > 4 && string_width(&route) + string_width(&effort) + ctx_width(bar_len) + if show_help { 10 } else { 0 } + 14 > right_max { bar_len -= 1; }
        let filled = ((ratio * bar_len as f64).round() as usize).min(bar_len);
        let bar_color = if ratio >= 0.86 { &t.red } else { &t.accent };
        let mut rx = w.saturating_sub(2);
        let render_right_piece = |screen: &mut Screen, rx: &mut usize, text: &str, style: Style| {
            let tw = string_width(text); if tw > *rx { return; }
            *rx -= tw; screen.write(*rx, hy, text, style, tw);
        };
        if show_help { let s = " · ? help "; if string_width(s) <= rx { rx -= string_width(s); screen.write(rx, hy, s, Style::new().fg(&t.faint).bg(&t.panel), string_width(s)); } }
        // right side, right-to-left order: help · ctx [blocks] 50.0% · effort · model
        if w >= 60 {
            render_right_piece(screen, &mut rx, &format!("{:.1}%", ratio * 100.0), Style::new().fg(bar_color).bg(&t.panel).bold());
            render_right_piece(screen, &mut rx, " ", Style::new().bg(&t.panel));
            render_right_piece(screen, &mut rx, "]", Style::new().fg(bar_color).bg(&t.panel).bold());
            let empty = bar_len.saturating_sub(filled);
            if empty > 0 { render_right_piece(screen, &mut rx, &"░".repeat(empty), Style::new().fg(&t.ctx_bar_empty).bg(&t.panel)); }
            if filled > 0 { render_right_piece(screen, &mut rx, &"█".repeat(filled), Style::new().fg(bar_color).bg(&t.panel).bold()); }
            render_right_piece(screen, &mut rx, "[", Style::new().fg(bar_color).bg(&t.panel).bold());
        }
        render_right_piece(screen, &mut rx, "ctx ", Style::new().fg(&t.faint).bg(&t.panel));
        render_right_piece(screen, &mut rx, " · ", Style::new().fg(&t.faint).bg(&t.panel));
        render_right_piece(screen, &mut rx, &effort, Style::new().fg(&t.gold).bg(&t.panel));
        render_right_piece(screen, &mut rx, " · ", Style::new().fg(&t.faint).bg(&t.panel));
        render_right_piece(screen, &mut rx, &route, Style::new().fg(&t.muted).bg(&t.panel));
        render_right_piece(screen, &mut rx, " model: ", Style::new().fg(&t.faint).bg(&t.panel));
        render_right_piece(screen, &mut rx, "●", Style::new().fg(&t.accent).bg(&t.panel).bold());
        let left_limit = rx.saturating_sub(1).max(x0 + 1);
        let mut lx = 1usize;
        for (text, style) in left { if lx >= left_limit { break; } let room = left_limit - lx; lx = screen.write(lx, hy, &truncate_width(&text, room), style, room); }
        // popup
        if let Some(popup) = &self.popup { if !popup.matches.is_empty() {
            let rows = popup.matches.len().min(6); let ph = rows + 2; let py = comp_top.saturating_sub(ph); let pw = main_w.min(86);
            if py >= 3 {
                screen.fill_rect(x0, py, pw, ph, Style::new().bg(&t.panel));
                screen.draw_box(x0, py, pw, ph, Style::new().fg(&t.border_focus).bg(&t.panel), Style::new().fg(&t.text).bg(&t.panel), Some(" COMMANDS "), Style::new().fg(&t.accent).bg(&t.panel).bold());
                let start = popup.index.saturating_sub(rows / 2).min(popup.matches.len().saturating_sub(rows));
                for i in 0..rows { let m = &popup.matches[start + i]; let selected = start + i == popup.index; let bg = if selected { t.selection_bg.clone() } else { t.panel.clone() };
                    if selected { screen.fill_rect(x0 + 1, py + 1 + i, pw - 2, 1, Style::new().bg(&bg)); }
                    let text = format!(" /{} {}  {}", m.name, m.args, m.description);
                    screen.write(x0 + 2, py + 1 + i, &truncate_width(&text, pw.saturating_sub(4)), Style::new().fg(if selected { &t.selection_fg } else { &t.text }).bg(&bg).bold(), pw.saturating_sub(4));
                }
            }
        } }
        // hit region for + New session
        let _ = &runtime_sel;
        // set mouse hit can't mutate self in &self; computed in render_screen wrapper? we use helper in handle_mouse_click with recompute: store via interior? simpler handle_mouse_click computes button rect from cols: btn_x and row 0.
    }
    fn render_welcome(&self, screen: &mut Screen, x: usize, y: usize, w: usize, h: usize) {
        let t = screen.theme.clone(); let sel = self.selection.as_ref(); let mode = &self.mode;
        let home = std::env::var("HOME").unwrap_or_default();
        let ws = compact_cwd(&self.host.cwd.to_string_lossy(), &home, 48);
        let mut rows: Vec<Vec<(String, Style)>> = Vec::new();
        rows.push(vec![(format!("v{VERSION}"), Style::new().fg(&t.faint)), ("  ·  DeepSeek-native terminal harness  ·  MIT".into(), Style::new().fg(&t.muted))]);
        if let Some(s) = sel {
            rows.push(vec![(format!("{}/{}", s.provider, s.model), Style::new().fg(&t.text_strong).bold()), ("  ·  ".into(), Style::new().fg(&t.faint)), (s.effort.clone(), Style::new().fg(&t.gold)), ("  ·  ".into(), Style::new().fg(&t.faint)), (format!("◆ {mode}"), Style::new().fg(&mode_color(&t, mode.as_str())).bold())]);
        } else { rows.push(vec![("No provider configured — open /provider to connect one".into(), Style::new().fg(&t.warning_text))]); }
        rows.push(vec![("⌂ ".into(), Style::new().fg(&t.accent2)), (ws, Style::new().fg(&t.muted)), (if self.host.trusted() { String::new() } else { "  ·  UNTRUSTED".into() }, Style::new().fg(&t.red).bold())]);
        rows.push(vec![]);
        rows.push(vec![("Ask anything".into(), Style::new().fg(&t.text).bold()), (" — type a prompt below, or press ".into(), Style::new().fg(&t.muted)), ("^K".into(), Style::new().fg(&t.accent2)), (" to manage sessions.".into(), Style::new().fg(&t.muted))]);
        rows.push(vec![
            ("/".into(), Style::new().fg(&t.accent).bold()), (" commands".into(), Style::new().fg(&t.muted)),
            ("   @".into(), Style::new().fg(&t.accent).bold()), (" files".into(), Style::new().fg(&t.muted)),
            ("   Shift+Tab".into(), Style::new().fg(&t.accent).bold()), (" mode".into(), Style::new().fg(&t.muted)),
            ("   ^P".into(), Style::new().fg(&t.accent).bold()), (" model".into(), Style::new().fg(&t.muted)),
            ("   ^K".into(), Style::new().fg(&t.accent).bold()), (" sessions".into(), Style::new().fg(&t.muted)),
            ("   ^N".into(), Style::new().fg(&t.accent).bold()), (" new".into(), Style::new().fg(&t.muted)),
        ]);
        let use_art = w >= BIG_LOGO_WIDTH + 4 && h >= BIG_LOGO_HEIGHT + 10;
        let art_h = if use_art { BIG_LOGO_HEIGHT + 1 } else { 1 };
        let total = art_h + rows.len();
        // main welcome shifted slightly lower than center-top (user asked to move it down)
        let start_y = y + ((h.saturating_sub(total)) as f64 * 0.55).floor() as usize;
        let mut cy = start_y;
        if use_art { self.draw_big_logo(screen, x, cy, w, &t); cy += art_h; }
        else { let brand = "◉ HAR⋆DEEP"; screen.write(x + w.saturating_sub(string_width(brand)) / 2, cy, brand, Style::new().fg(&t.accent).bg(&t.bg).bold(), w); cy += 1; }
        for row in rows {
            if cy >= y + h { break; }
            let total_w: usize = row.iter().map(|(s, _)| string_width(s)).sum();
            let mut cx = x + w.saturating_sub(total_w) / 2;
            for (text, style) in row { if cx >= x + w { break; } let room = x + w - cx; cx = screen.write(cx, cy, &truncate_width(&text, room), style, room); }
            cy += 1;
        }
    }
    fn layout_fingerprint(&self, width: usize) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        width.hash(&mut h); self.theme_name.hash(&mut h);
        for id in &self.expanded_tools { id.hash(&mut h); }
        self.transcript.len().hash(&mut h);
        let mut has_running = false;
        for b in &self.transcript {
            match b {
                Block::User { text, clock, images } => { 0u8.hash(&mut h); text.len().hash(&mut h); clock.hash(&mut h); images.hash(&mut h); }
                Block::Assistant { text, reasoning, latency_ms, ttft_ms, usage, .. } => { 1u8.hash(&mut h); text.len().hash(&mut h); reasoning.len().hash(&mut h); latency_ms.hash(&mut h); ttft_ms.hash(&mut h); usage.as_ref().map(|u| (u.input_tokens, u.output_tokens, u.reasoning_tokens)).hash(&mut h); }
                Block::Tool { id, name, args_summary, output, status, duration_ms, expanded, .. } => { 2u8.hash(&mut h); id.hash(&mut h); name.hash(&mut h); args_summary.len().hash(&mut h); output.len().hash(&mut h); status.hash(&mut h); duration_ms.hash(&mut h); expanded.hash(&mut h); if status == "running" { has_running = true; } }
                Block::Notice { tone, text } => { 3u8.hash(&mut h); tone.hash(&mut h); text.len().hash(&mut h); }
                Block::Divider { label } => { 5u8.hash(&mut h); label.hash(&mut h); }
                Block::Error { message } => { 4u8.hash(&mut h); message.len().hash(&mut h); }
            }
        }
        if has_running { (self.now_ms() / 1000, self.tick_count / 4).hash(&mut h); }
        h.finish()
    }
    fn refresh_layout_cache(&self, width: usize) {
        let key = self.layout_fingerprint(width);
        let stale = self.layout_cache.borrow().as_ref().map(|c| c.key != key).unwrap_or(true);
        if stale {
            let (lines, block_starts, hits) = self.build_completed_layout(width);
            *self.layout_cache.borrow_mut() = Some(LayoutCache { key, lines, block_starts, hits });
        }
    }
    fn build_streaming_lines(&self, width: usize) -> Vec<TLine> {
        let t = self.theme(); let w = width.max(28); let mut lines: Vec<TLine> = Vec::new();
        macro_rules! push { ($segs:expr, $bg:expr) => { lines.push(TLine { segs: $segs, bg: $bg }) }; }
        if let Some(s) = &self.streaming {
            let now = self.now_ms();
            let has_reasoning = !s.reasoning.trim().is_empty();
            let thinking_pending = self.thinking_started_at.is_some() && s.text.is_empty();
            let show_thinking = has_reasoning || thinking_pending;
            let thinking_active = s.text.is_empty() && show_thinking;
            if !s.text.is_empty() || !show_thinking {
                let header = vec![Seg { right: false, text: "●".into(), style: Style::new().fg(&t.accent).bold() }, Seg { right: false, text: " HAR".into(), style: Style::new().fg(&t.accent).bold() }, Seg { right: false, text: format!("  {} streaming", spinner(self.tick_count)), style: Style::new().fg(&t.muted) }];
                push!(header, None);
            }
            if show_thinking {
                let think_lines = thinking_display_lines(&s.reasoning);
                let started = self.thinking_started_at.unwrap_or(s.started_at);
                let elapsed = now.saturating_sub(started) as f64 / 1000.0;
                let mut head = vec![
                    Seg { right: false, text: "✶".into(), style: Style::new().fg(&t.purple).bold() },
                    Seg { right: false, text: " HAR · Thought".into(), style: Style::new().fg(&t.accent).bold() },
                ];
                if thinking_active {
                    head.push(Seg { right: false, text: format!(" {}", spinner(self.tick_count)), style: Style::new().fg(&t.accent2).bold() });
                } else {
                    head.push(Seg { right: false, text: format!(" · {:.1}s", elapsed), style: Style::new().fg(&t.muted) });
                    head.push(Seg { right: false, text: format!(" · {} lines", think_lines.len()), style: Style::new().fg(&t.muted) });
                }
                push!(head, None);
                let max_rows = 3usize;
                let start = think_lines.len().saturating_sub(max_rows);
                if start > 0 {
                    push!(vec![
                        Seg { right: false, text: "│ ".into(), style: Style::new().fg(&t.purple) },
                        Seg { right: false, text: format!("… {} earlier lines hidden", start), style: Style::new().fg(&t.faint).italic() },
                    ], None);
                }
                for line in think_lines.iter().skip(start) {
                    let clipped = truncate_width(line, w.saturating_sub(4));
                    push!(vec![
                        Seg { right: false, text: "│ ".into(), style: Style::new().fg(&t.purple) },
                        Seg { right: false, text: clipped, style: Style::new().fg(&t.muted).italic() },
                    ], None);
                }
            }
            if s.text.is_empty() { push!(vec![Seg { right: false, text: "  ".into(), style: Style::new() }, Seg { right: false, text: "▌".into(), style: Style::new().fg(&t.accent).bold() }], None); }
            else {
                let md = format_markdown_lines(&s.text, w.saturating_sub(4), &t);
                let n = md.len();
                for (i, (segs, bg)) in md.into_iter().enumerate() { let mut all = vec![Seg { right: false, text: "  ".into(), style: Style::new() }]; all.extend(segs); if i + 1 == n { all.push(Seg { right: false, text: "▌".into(), style: Style::new().fg(&t.accent).bold() }); } push!(all, bg); }
            }
        }
        lines
    }
    fn build_transcript_layout(&self, width: usize) -> (Vec<TLine>, Vec<(usize, usize)>, Vec<(usize, HitTarget)>) {
        self.refresh_layout_cache(width);
        let (mut lines, starts, hits) = {
            let c = self.layout_cache.borrow();
            let c = c.as_ref().unwrap();
            (c.lines.clone(), c.block_starts.clone(), c.hits.clone())
        };
        lines.extend(self.build_streaming_lines(width));
        while lines.last().map(|l| l.segs.is_empty() && l.bg.is_none()).unwrap_or(false) { lines.pop(); }
        (lines, starts, hits)
    }
    fn build_completed_layout(&self, width: usize) -> (Vec<TLine>, Vec<(usize, usize)>, Vec<(usize, HitTarget)>) {
        let t = self.theme(); let w = width.max(28); let mut lines: Vec<TLine> = Vec::new();
        let mut block_starts: Vec<(usize, usize)> = Vec::new();
        let mut hits: Vec<(usize, HitTarget)> = Vec::new();
        let now = self.now_ms(); let tick = self.tick_count;
        macro_rules! push { ($segs:expr, $bg:expr) => { lines.push(TLine { segs: $segs, bg: $bg }) }; }
        let mut bi = 0usize;
        while bi < self.transcript.len() {
            let group_kind = if let Block::Tool { name, args_summary, .. } = &self.transcript[bi] {
                if name == "bash" && is_collapsible_bash_command(args_summary) { Some("bash") }
                else if is_explore_tool(name) { Some("explore") }
                else { None }
            } else { None };
            if let Some(kind) = group_kind {
                let mut indices = vec![bi];
                let mut j = bi + 1;
                while j < self.transcript.len() {
                    let same = if let Block::Tool { name, args_summary, .. } = &self.transcript[j] {
                        if kind == "bash" { name == "bash" && is_collapsible_bash_command(args_summary) } else { is_explore_tool(name) }
                    } else { false };
                    if same { indices.push(j); j += 1; } else { break; }
                }
                for idx in &indices { block_starts.push((*idx, lines.len())); }
                if indices.len() == 1 {
                    if let Block::Tool { id, name, args_summary, output, status, duration_ms, started_at, expanded, .. } = &self.transcript[bi] {
                        let is_expanded = *expanded || self.expanded_tools.contains(id);
                        let card = render_tool_card(name, args_summary, output, status, *duration_ms, *started_at, now, tick, is_expanded, w, &t);
                        let target = HitTarget::Tool(id.clone());
                        for line in card { lines.push(line); hits.push((lines.len() - 1, target.clone())); }
                    }
                } else {
                    let first_id = if let Block::Tool { id, .. } = &self.transcript[indices[0]] { id.clone() } else { String::new() };
                    let key = format!("group:{kind}:{first_id}");
                    let expanded = self.expanded_tools.contains(&key);
                    let summary = if kind == "bash" { bash_group_summary(&indices, &self.transcript, now, tick, &t) } else { explore_group_summary(&indices, &self.transcript, now, tick, &t) };
                    lines.push(summary); hits.push((lines.len() - 1, HitTarget::Group(key.clone())));
                    if expanded {
                        for idx in &indices {
                            if let Block::Tool { name, args_summary, output, status, duration_ms, started_at, .. } = &self.transcript[*idx] {
                                let card = render_tool_card(name, args_summary, output, status, *duration_ms, *started_at, now, tick, true, w, &t);
                                for line in card { lines.push(line); hits.push((lines.len() - 1, HitTarget::Group(key.clone()))); }
                            }
                        }
                    } else {
                        for idx in &indices {
                            if let Block::Tool { output, status, .. } = &self.transcript[*idx] {
                                if status == "failed" && !output.trim().is_empty() {
                                    let clean = strip_ansi(output); let all: Vec<&str> = clean.trim_end_matches('\n').lines().collect(); let start = all.len().saturating_sub(3);
                                    for (i, line) in all[start..].iter().enumerate() {
                                        let segs = vec![
                                            Seg { right: false, text: "   ".into(), style: Style::new() },
                                            Seg { right: false, text: if i == 0 { "⎿  ".into() } else { "   ".into() }, style: Style::new().fg(&t.red) },
                                            Seg { right: false, text: truncate_width(line, w.saturating_sub(7)), style: Style::new().fg(&t.red) },
                                        ];
                                        lines.push(TLine { segs, bg: None });
                                        hits.push((lines.len() - 1, HitTarget::Group(key.clone())));
                                    }
                                }
                            }
                        }
                    }
                }
                // Leave one blank line after every tool card or group before the next item.
                if j < self.transcript.len() { push!(vec![], None); }
                bi = j; continue;
            }
            block_starts.push((bi, lines.len()));
            let block = &self.transcript[bi];
            match block {
                Block::User { text, clock, images } => {
                    let max_bubble = ((w as f64 * 0.72) as usize).clamp(24, w.saturating_sub(2));
                    let wrapped_lines = wrap_text(text, max_bubble.saturating_sub(4).max(4));
                    let content_w = wrapped_lines.iter().map(|l| string_width(l)).max().unwrap_or(0);
                    let bubble_w = (content_w + 4).max(5).min(max_bubble);
                    let label = format!("YOU{} {}", clock.as_ref().map(|c| format!(" · {c}")).unwrap_or_default(), if *images > 0 { format!(" · {images} image{}", if *images == 1 { "" } else { "s" }) } else { String::new() });
                    let lw = string_width(&label).min(max_bubble.saturating_sub(3));
                    let hsegs = vec![
                        Seg { right: false, text: "▌ ".into(), style: Style::new().fg(&t.user_label).bold() },
                        Seg { right: false, text: truncate_width(&label, lw), style: Style::new().fg(&t.user_label).bold() },
                    ];
                    push!(hsegs, None);
                    for line in wrapped_lines {
                        let text_w = string_width(&line).min(bubble_w.saturating_sub(3));
                        let pad = bubble_w.saturating_sub(text_w + 3);
                        let segs = vec![
                            Seg { right: false, text: "▌".into(), style: Style::new().fg(&t.user_label) },
                            Seg { right: false, text: format!("  {line}{}", " ".repeat(pad)), style: Style::new().fg(&t.text).bg(&t.user_bg) },
                        ];
                        push!(segs, None);
                    }
                }
                Block::Assistant { text, reasoning, latency_ms, ttft_ms, usage, .. } => {
                    let next_visible = next_visible_block(&self.transcript, bi + 1);
                    let intermediate = matches!(next_visible, Some((_, Block::Tool { .. })));
                    if !intermediate {
                        let mut header = vec![Seg { right: false, text: "●".into(), style: Style::new().fg(&t.assistant_label).bold() }, Seg { right: false, text: " HAR".into(), style: Style::new().fg(&t.assistant_label).bold() }];
                        let mut meta = Vec::new(); if let Some(l) = latency_ms { meta.push(format_duration(*l as f64)); } if let Some(tt) = ttft_ms { meta.push(format!("ttft {}", format_duration(*tt as f64))); }
                        if let Some(u) = usage {
                            meta.push(format!("{} in / {} out", format_tokens(u.input_tokens as f64), format_tokens(u.output_tokens as f64)));
                            if let Some(tps) = token_speed(u, *latency_ms, *ttft_ms) { meta.push(format!("{:.1} tk/s", tps)); }
                        }
                        if !meta.is_empty() { header.push(Seg { right: false, text: format!("  · {}", meta.join(" · ")), style: Style::new().fg(&t.faint) }); }
                        push!(header, None);
                    }
                    if !reasoning.trim().is_empty() {
                        let key = format!("thinking:{bi}");
                        let expanded = self.expanded_tools.contains(&key);
                        lines.push(thinking_summary_line(reasoning, *latency_ms, &t));
                        hits.push((lines.len() - 1, HitTarget::Thinking(bi)));
                        if expanded {
                            for line in render_thinking_inline(reasoning, w, &t) {
                                lines.push(line);
                                hits.push((lines.len() - 1, HitTarget::Thinking(bi)));
                            }
                        }
                    }
                    if !text.trim().is_empty() {
                        for md in format_markdown_lines(text, w.saturating_sub(4), &t) {
                            let mut segs = vec![Seg { right: false, text: "  ".into(), style: Style::new() }];
                            segs.extend(md.0);
                            push!(segs, md.1);
                        }
                    }
                }
                Block::Tool { id, name, args_summary, output, status, duration_ms, started_at, expanded, .. } => {
                    let is_expanded = *expanded || self.expanded_tools.contains(id);
                    let card = render_tool_card(name, args_summary, output, status, *duration_ms, *started_at, now, tick, is_expanded, w, &t);
                    let target = HitTarget::Tool(id.clone());
                    for line in card { lines.push(line); hits.push((lines.len() - 1, target.clone())); }
                }
                Block::Divider { label } => {
                    let lw = string_width(label);
                    if w > lw + 2 {
                        let dashes = w - lw;
                        let left = dashes / 2;
                        let right = dashes - left;
                        push!(vec![
                            Seg { right: false, text: "-".repeat(left), style: Style::new().fg(&t.muted) },
                            Seg { right: false, text: label.clone(), style: Style::new().fg(&t.accent2).bold() },
                            Seg { right: false, text: "-".repeat(right), style: Style::new().fg(&t.muted) },
                        ], None);
                    } else {
                        push!(vec![Seg { right: false, text: format!("-{label}-"), style: Style::new().fg(&t.accent2).bold() }], None);
                    }
                }
                Block::Notice { tone, text } => {
                    let color = match tone.as_str() { "success" => &t.green, "warning" => &t.amber, "error" => &t.red, "muted" => &t.muted, _ => &t.accent2 };
                    for (i, line) in wrap_text(text, w.saturating_sub(4)).iter().enumerate() { push!(vec![Seg { right: false, text: format!(" {} {line}", if i == 0 { "◆" } else { " " }), style: Style::new().fg(color).italic() }], None); }
                }
                Block::Error { message } => {
                    let mut segs = vec![Seg { right: false, text: " ▌".into(), style: Style::new().fg(&t.red).bg(&t.error_bg).bold() }, Seg { right: false, text: " ERROR".into(), style: Style::new().fg(&t.red).bg(&t.error_bg).bold() }];
                    push!(segs, Some(t.error_bg.clone()));
                    for line in wrap_text(message, w.saturating_sub(5)) { segs = vec![Seg { right: false, text: " ▌".into(), style: Style::new().fg(&t.red).bg(&t.error_bg) }, Seg { right: false, text: format!("  {line}"), style: Style::new().fg(&t.error_text).bg(&t.error_bg) }]; push!(segs, Some(t.error_bg.clone())); }
                }
            }
            let next_visible = next_visible_block(&self.transcript, bi + 1);
            let cur_assistant = matches!(block, Block::Assistant { .. });
            let cur_tool = matches!(block, Block::Tool { .. });
            let next_is_tool = matches!(next_visible, Some((_, Block::Tool { .. })));
            let _next_intermediate = match next_visible { Some((ni, Block::Assistant { .. })) => matches!(next_visible_block(&self.transcript, ni + 1), Some((_, Block::Tool { .. }))), _ => false };
            if cur_tool || !(cur_assistant && next_is_tool) {
                if bi + 1 < self.transcript.len() { push!(vec![], None); }
            }
            bi += 1;
        }
        while lines.last().map(|l| l.segs.is_empty() && l.bg.is_none()).unwrap_or(false) { lines.pop(); }
        (lines, block_starts, hits)
    }
    fn build_transcript_lines(&self, width: usize) -> Vec<TLine> { self.build_transcript_layout(width).0 }
    fn render_overlay(&self, screen: &mut Screen, overlay: &Overlay) {
        let t = screen.theme.clone(); let sw = screen.width; let sh = screen.height;
        match overlay {
            Overlay::ProviderList { index, message } => {
                let cfg = self.host.config();
                let w = (sw.saturating_sub(6)).min(92).max(50); let cw = w.saturating_sub(4);
                let entry_lines: Vec<Vec<String>> = cfg.providers.iter().map(|(id, p)| {
                    let active = if *id == cfg.provider { "●" } else { "○" };
                    let line = format!(" {active} {id} · {} · {} · {} model(s)", p.kind, p.base_url, p.models.len());
                    wrap_popup_lines(&[line], cw)
                }).collect();
                let total_show: usize = entry_lines.iter().take(12).map(|v| v.len()).sum();
                let h = (total_show + 8).max(12).min(sh.saturating_sub(2));
                let x = (sw.saturating_sub(w)) / 2; let y = (sh.saturating_sub(h)) / 2;
                screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
                screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(" PROVIDERS "), Style::new().fg(&t.accent).bg(&t.overlay_bg).bold());
                let cx = x + 2; let mut cy = y + 2;
                if entry_lines.is_empty() { write_wrapped(screen, cx, cy, "No providers configured. Press a to add one.", Style::new().fg(&t.muted).bg(&t.overlay_bg), cw, 2); }
                let avail = h.saturating_sub(6).max(1);
                let sel = (*index).min(entry_lines.len().saturating_sub(1));
                let mut start = sel;
                let mut used = entry_lines.get(start).map(|v| v.len()).unwrap_or(0);
                while start > 0 { let ph = entry_lines[start - 1].len(); if used + ph > avail { break; } used += ph; start -= 1; }
                let mut used = 0usize;
                for (i, wrapped) in entry_lines.iter().enumerate().skip(start) {
                    if used + wrapped.len() > avail { break; }
                    let selected = i == *index; let bg = if selected { t.selection_bg.clone() } else { t.overlay_bg.clone() };
                    for line in wrapped {
                        if selected { screen.fill_rect(cx - 1, cy, cw + 2, 1, Style::new().bg(&bg)); }
                        screen.write(cx, cy, line, Style::new().fg(if selected { &t.selection_fg } else { &t.text }).bg(&bg).bold(), cw);
                        cy += 1; used += 1;
                    }
                }
                if let Some(msg) = message { write_wrapped(screen, cx, cy + 1, msg, Style::new().fg(&t.green).bg(&t.overlay_bg), cw, 2); }
                write_popup_footer(screen, cx, y + h - 2, "↑↓ select · Enter edit · a add · f fetch models · d delete · Esc close", Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
            }
            Overlay::ProviderEdit { edit, message } => {
                let w = (sw.saturating_sub(8)).min(84).max(46); let h = 20.min(sh.saturating_sub(2)).max(12);
                let x = (sw.saturating_sub(w)) / 2; let y = (sh.saturating_sub(h)) / 2;
                screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
                screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(if edit.id.is_some() { " EDIT PROVIDER " } else { " ADD PROVIDER " }), Style::new().fg(&t.accent).bg(&t.overlay_bg).bold());
                let cx = x + 3; let cw = w.saturating_sub(6); let mut cy = y + 2;
                let fields = [("kind", format!("‹ {} ›", provider_kind_label(&edit.kind))), ("base URL", edit.base_url.clone()), ("api key", if edit.api_key.is_empty() { String::new() } else { "•".repeat(edit.api_key.chars().count().min(56)) })];
                for (i, (label, value)) in fields.iter().enumerate() {
                    let active = edit.field == i; let bg = if active { t.panel_alt.clone() } else { t.overlay_bg.clone() };
                    let shown = if value.is_empty() && i > 0 { if i == 1 { "https://…".into() } else { "paste API key (leave blank to keep existing)".into() } } else { value.clone() };
                    let wrapped = wrap_popup_lines(&[shown], cw.saturating_sub(14).max(8));
                    for (li, vline) in wrapped.iter().take(3).enumerate() {
                        if cy >= y + h - 4 { break; }
                        if active { screen.fill_rect(cx.saturating_sub(1), cy, cw + 2, 1, Style::new().bg(&bg)); }
                        if li == 0 { screen.write(cx, cy, &format!("{} {}", if active { "›" } else { " " }, pad_width(label, 9, "left")), Style::new().fg(if active { &t.accent } else { &t.muted }).bg(&bg).bold(), 12); }
                        else { screen.write(cx, cy, &" ".repeat(12), Style::new().bg(&bg), 12); }
                        screen.write(cx + 13, cy, vline, Style::new().fg(if value.is_empty() && i > 0 { &t.faint } else if active { &t.text_strong } else { &t.text }).bg(&bg).italic(), cw.saturating_sub(14));
                        cy += 1;
                    }
                }
                cy += 1;
                let models_text = format!("models: {}", if edit.models.is_empty() { "(fetched on save / press f)".into() } else { edit.models.join(", ") });
                let mlines = wrap_popup_lines(&[models_text], cw);
                let room = (y + h - 4).saturating_sub(cy).max(1);
                for line in mlines.iter().take(room) { screen.write(cx, cy, line, Style::new().fg(&t.muted).bg(&t.overlay_bg), cw); cy += 1; }
                if let Some(m) = message.as_ref().or(edit.message.as_ref()) {
                    let room = (y + h - 3).saturating_sub(cy + 1).max(1);
                    write_wrapped(screen, cx, cy + 1, &format!("! {m}"), Style::new().fg(&t.red).bg(&t.overlay_bg), cw, room);
                }
                write_popup_footer(screen, cx, y + h - 2, "↑↓ field · ←→ kind · Enter save · Esc close", Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
            }
            Overlay::ProviderConfirmDelete { id, index } => {
                let w = (sw.saturating_sub(6)).min(72).max(44); let h = 14.min(sh.saturating_sub(2)).max(10);
                let x = (sw.saturating_sub(w)) / 2; let y = (sh.saturating_sub(h)) / 2;
                screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
                screen.draw_box(x, y, w, h, Style::new().fg(&t.red).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(" REMOVE PROVIDER "), Style::new().fg(&t.red).bg(&t.overlay_bg).bold());
                let cx = x + 3; let cw = w.saturating_sub(6); let mut cy = y + 2;
                cy += write_wrapped(screen, cx, cy, &format!("Remove provider \"{id}\"?"), Style::new().fg(&t.text_strong).bg(&t.overlay_bg).bold(), cw, 2);
                cy += write_wrapped(screen, cx, cy, "Its saved API key and model list will be removed.", Style::new().fg(&t.muted).bg(&t.overlay_bg), cw, 2);
                cy += 1;
                let opts = ["Cancel".to_string(), format!("Remove {id}")];
                for (i, opt) in opts.iter().enumerate() {
                    let selected = *index == i; let bg = if selected { t.selection_bg.clone() } else { t.overlay_bg.clone() };
                    let wrapped = wrap_popup_lines(&[format!("{} {}", if selected { "›" } else { " " }, opt)], cw);
                    for line in wrapped {
                        if cy >= y + h - 2 { break; }
                        if selected { screen.fill_rect(cx - 1, cy, cw + 2, 1, Style::new().bg(&bg)); }
                        screen.write(cx, cy, &line, Style::new().fg(if selected { &t.selection_fg } else if i == 1 { &t.red } else { &t.text }).bg(&bg).bold(), cw);
                        cy += 1;
                    }
                }
                write_popup_footer(screen, cx, y + h - 2, "Enter confirm removal · Esc cancel · ↑↓ choose", Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
            }
            Overlay::Model { index, entries, effort, message, .. } => {
                let w = (sw.saturating_sub(6)).min(86).max(46); let cw = w.saturating_sub(4);
                let entry_lines: Vec<Vec<String>> = entries.iter().enumerate().map(|(i, (p, m))| {
                    let current = self.selection.as_ref().map(|s| s.provider == *p && s.model == *m).unwrap_or(false);
                    let info = infer_model_info(p, m, Some(&self.host.config()));
                    let line = format!(" {} {}/{}  ·  {} ctx · effort {}{}", if current { "●" } else { "○" }, p, m, format_tokens(info.context_window as f64), effort, if i == *index { "  ←" } else { "" });
                    wrap_popup_lines(&[line], cw)
                }).collect();
                let total_show: usize = entry_lines.iter().take(12).map(|v| v.len()).sum();
                let h = (total_show + 8).max(12).min(sh.saturating_sub(2));
                let x = (sw.saturating_sub(w)) / 2; let y = (sh.saturating_sub(h)) / 2;
                screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
                screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(" MODEL DECK "), Style::new().fg(&t.accent).bg(&t.overlay_bg).bold());
                let cx = x + 2; let mut cy = y + 2;
                if entries.is_empty() { write_wrapped(screen, cx, cy, "No models configured — add a provider with /provider.", Style::new().fg(&t.warning_text).bg(&t.overlay_bg), cw, 2); }
                let rows = h.saturating_sub(8).max(1);
                let sel = (*index).min(entry_lines.len().saturating_sub(1));
                let mut start = sel;
                let mut used = entry_lines.get(start).map(|v| v.len()).unwrap_or(0);
                while start > 0 { let ph = entry_lines[start - 1].len(); if used + ph > rows { break; } used += ph; start -= 1; }
                let mut used = 0usize;
                for (i, wrapped) in entry_lines.iter().enumerate().skip(start) {
                    if used + wrapped.len() > rows { break; }
                    let selected = i == *index; let bg = if selected { t.selection_bg.clone() } else { t.overlay_bg.clone() };
                    for line in wrapped {
                        if selected { screen.fill_rect(cx - 1, cy, cw + 2, 1, Style::new().bg(&bg)); }
                        screen.write(cx, cy, line, Style::new().fg(if selected { &t.selection_fg } else { &t.text }).bg(&bg).bold(), cw);
                        cy += 1; used += 1;
                    }
                }
                if let Some(msg) = message {
                    let ml = wrap_popup_lines(&[msg.clone()], cw);
                    let start_y = (y + h - 3).saturating_sub(ml.len());
                    for (i, line) in ml.iter().enumerate() { if start_y + i < y + h - 2 { screen.write(cx, start_y + i, line, Style::new().fg(&t.red).bg(&t.overlay_bg), cw); } }
                }
                let hint = if entries.len() > 1 { format!("↑↓/jk move · {}/{} · e effort · Enter switch · Esc close", (*index + 1).min(entries.len()), entries.len()) } else { "↑↓/jk move · e cycle effort · Enter switch · Esc close".into() };
                write_popup_footer(screen, cx, y + h - 2, &hint, Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
            }
            Overlay::Sessions { index, query, mode, entries, message } => {
                let w = (sw.saturating_sub(6)).min(94).max(52); let h = (sh.saturating_sub(4)).min(26).max(14);
                let x = (sw.saturating_sub(w)) / 2; let y = (sh.saturating_sub(h)) / 2;
                screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
                let title = match mode { SessionMode::ConfirmDelete { .. } => " DELETE SESSION ", _ => " SESSIONS " };
                screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(title), Style::new().fg(&t.accent).bg(&t.overlay_bg).bold());
                let cx = x + 3; let cw = w.saturating_sub(6);
                if let SessionMode::ConfirmDelete { id, title: stitle, choice } = mode {
                    let mut cy = y + 2;
                    cy += write_wrapped(screen, cx, cy, &format!("Delete session \"{stitle}\"?"), Style::new().fg(&t.text_strong).bg(&t.overlay_bg).bold(), cw, 2);
                    cy += write_wrapped(screen, cx, cy, &format!("{id} and its transcript will be removed permanently."), Style::new().fg(&t.muted).bg(&t.overlay_bg), cw, 2);
                    cy += 1;
                    for (i, opt) in ["Cancel".to_string(), format!("Delete {}", id.chars().take(14).collect::<String>())].iter().enumerate() {
                        let selected = *choice == i; let bg = if selected { t.selection_bg.clone() } else { t.overlay_bg.clone() };
                        let wrapped = wrap_popup_lines(&[format!("{} {}", if selected { "›" } else { " " }, opt)], cw);
                        for line in wrapped {
                            if cy >= y + h - 2 { break; }
                            if selected { screen.fill_rect(cx - 1, cy, cw + 2, 1, Style::new().bg(&bg)); }
                            screen.write(cx, cy, &line, Style::new().fg(if selected { &t.selection_fg } else if i == 1 { &t.red } else { &t.text }).bg(&bg).bold(), cw);
                            cy += 1;
                        }
                    }
                    write_popup_footer(screen, cx, y + h - 2, "Enter confirm deletion · Esc cancel · ↑↓ choose", Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
                    return;
                }
                let searching = matches!(mode, SessionMode::Search);
                let search_line = format!("Search: {} {}", query, if searching { "▌" } else { "  (press / to search)" });
                let search_wrapped = wrap_popup_lines(&[search_line], cw);
                let search_lines = search_wrapped.len().min(2);
                for (i, line) in search_wrapped.iter().take(search_lines).enumerate() { screen.write(cx, y + 2 + i, line, Style::new().fg(if searching { &t.accent } else { &t.muted }).bg(&t.overlay_bg), cw); }
                let entries_y = y + 2 + search_lines + 1;
                let mut cy = entries_y; let rows = (y + h - 4).saturating_sub(entries_y).max(1);
                if entries.is_empty() { write_wrapped(screen, cx, cy, "No sessions in this workspace.", Style::new().fg(&t.muted).bg(&t.overlay_bg), cw, 2); }
                let entry_lines: Vec<Vec<String>> = entries.iter().map(|m| {
                    let current = self.runtime_id.as_deref() == Some(m.id.as_str());
                    let time = m.updated_at.replace('T', " ").chars().take(16).collect::<String>();
                    let line = format!(" {} {} · {} · {}/{} · {}", if current { "●" } else { "○" }, m.id, time, m.provider, m.model, m.title);
                    wrap_popup_lines(&[line], cw)
                }).collect();
                let sel = (*index).min(entry_lines.len().saturating_sub(1));
                let mut start = sel;
                let mut used = entry_lines.get(start).map(|v| v.len()).unwrap_or(0);
                while start > 0 { let ph = entry_lines[start - 1].len(); if used + ph > rows { break; } used += ph; start -= 1; }
                let mut used = 0usize;
                for (i, wrapped) in entry_lines.iter().enumerate().skip(start) {
                    if used + wrapped.len() > rows { break; }
                    let selected = i == *index; let bg = if selected { t.selection_bg.clone() } else { t.overlay_bg.clone() };
                    for line in wrapped {
                        if selected { screen.fill_rect(cx - 1, cy, cw + 2, 1, Style::new().bg(&bg)); }
                        screen.write(cx, cy, line, Style::new().fg(if selected { &t.selection_fg } else { &t.text }).bg(&bg), cw);
                        cy += 1; used += 1;
                    }
                }
                if let Some(msg) = message {
                    let ml = wrap_popup_lines(&[msg.clone()], cw);
                    let start_y = (y + h - 3).saturating_sub(ml.len());
                    for (i, line) in ml.iter().enumerate() { if start_y + i < y + h - 2 { screen.write(cx, start_y + i, line, Style::new().fg(&t.green).bg(&t.overlay_bg), cw); } }
                }
                write_popup_footer(screen, cx, y + h - 2, "↑↓ switch · Enter resume · n new · f fork · a archive · d delete · / search · Esc close", Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
            }
            Overlay::Tree { index, entries } => {
                let (w, h, x, y, cw) = self.tree_overlay_geom(entries);
                screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
                screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(" CONVERSATION TREE "), Style::new().fg(&t.accent).bg(&t.overlay_bg).bold());
                let cx = x + 3;
                if entries.is_empty() {
                    screen.write(cx, y + 2, "No conversation yet — send a prompt first.", Style::new().fg(&t.muted).bg(&t.overlay_bg), cw);
                } else {
                    let visible = self.tree_visible_lines(entries, *index);
                    for (row, (_i, line, selected)) in visible.iter().enumerate() {
                        let cy = y + 2 + row;
                        let bg = if *selected { t.selection_bg.clone() } else { t.overlay_bg.clone() };
                        if *selected { screen.fill_rect(x + 1, cy, w.saturating_sub(2), 1, Style::new().bg(&bg)); }
                        screen.write(cx, cy, line, Style::new().fg(if *selected { &t.selection_fg } else { &t.text }).bg(&bg), cw);
                    }
                }
                write_popup_footer(screen, cx, y + h - 2, "↑↓/jk move · Enter or click jumps · Esc close", Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
            }
            Overlay::Text { title, lines, scroll } => {
                let w = (sw.saturating_sub(6)).min(100).max(48); let h = overlay_text_height(title, lines, sw, sh);
                let x = (sw.saturating_sub(w)) / 2; let y = (sh.saturating_sub(h)) / 2;
                screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
                screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(&format!(" {title} ")), Style::new().fg(&t.accent).bg(&t.overlay_bg).bold());
                let cx = x + 2; let cw = w.saturating_sub(4); let rows = h.saturating_sub(4);
                let wrapped = overlay_wrapped_lines(title, lines, cw);
                let max_scroll = wrapped.len().saturating_sub(rows);
                let sc = (*scroll).min(max_scroll);
                let context_view = title.starts_with("CONTEXT TIDE");
                for (i, line) in wrapped.iter().skip(sc).take(rows).enumerate() {
                    if context_view { write_context_overlay_line(screen, cx, y + 2 + i, line, &t, cw); }
                    else { screen.write(cx, y + 2 + i, line, Style::new().fg(&t.text).bg(&t.overlay_bg), cw); }
                }
                let footer = if max_scroll > 0 { format!("↑↓ scroll · {}/{} · Esc close", sc + 1, max_scroll + 1) } else { "↑↓ scroll · Esc close".into() };
                write_popup_footer(screen, cx, y + h - 2, &footer, Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
            }
            Overlay::Help { scroll } => {
                let w = (sw.saturating_sub(6)).min(96).max(48); let h = (sh.saturating_sub(4)).min(28).max(12);
                let x = (sw.saturating_sub(w)) / 2; let y = (sh.saturating_sub(h)) / 2;
                screen.fill_rect(x, y, w, h, Style::new().bg(&t.overlay_bg));
                screen.draw_box(x, y, w, h, Style::new().fg(&t.border_focus).bg(&t.overlay_bg), Style::new().fg(&t.text).bg(&t.overlay_bg), Some(" HELP "), Style::new().fg(&t.accent).bg(&t.overlay_bg).bold());
                let lines = help_lines();
                let cx = x + 2; let cw = w.saturating_sub(4); let rows = h.saturating_sub(4);
                let wrapped = wrap_popup_lines(&lines, cw);
                let max_scroll = wrapped.len().saturating_sub(rows);
                let sc = (*scroll).min(max_scroll);
                for (i, line) in wrapped.iter().skip(sc).take(rows).enumerate() { screen.write(cx, y + 2 + i, line, Style::new().fg(&t.text).bg(&t.overlay_bg), cw); }
                write_popup_footer(screen, cx, y + h - 2, "↑↓ scroll · Esc close", Style::new().fg(&t.faint).bg(&t.overlay_bg), cw);
            }
        }
    }
}
#[derive(Clone)]
struct Seg { text: String, style: Style, right: bool }
impl Seg { fn plain(text: String) -> Self { Self { text, style: Style::new(), right: false } }
}
#[derive(Clone)]
struct TLine { segs: Vec<Seg>, bg: Option<String> }
#[derive(Clone, Debug)]
enum HitTarget { Tool(String), Group(String), Thinking(usize) }
struct LayoutCache { key: u64, lines: Vec<TLine>, block_starts: Vec<(usize, usize)>, hits: Vec<(usize, HitTarget)> }
fn draw_transcript_line(screen: &mut Screen, line: &TLine, x0: usize, sy: usize, main_w: usize) {
    let mut cx = x0;
    if let Some(bg) = &line.bg { screen.fill_rect(x0, sy, main_w, 1, Style::new().bg(bg)); }
    for seg in &line.segs {
        if cx >= x0 + main_w { break; }
        let room = x0 + main_w - cx;
        if seg.right {
            let total_right: usize = line.segs.iter().filter(|s| s.right).map(|s| string_width(&s.text)).sum();
            let target = (x0 + main_w).saturating_sub(total_right);
            if cx < target { cx = target; }
        }
        cx = screen.write(cx, sy, &truncate_width(&seg.text, room), seg.style.clone(), room);
    }
}
fn split_table_row(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if let Some(x) = s.strip_prefix('|') { s = x; }
    if let Some(x) = s.strip_suffix('|') { s = x; }
    s.split('|').map(|c| strip_inline(c.trim())).collect()
}
fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    if !t.contains('|') { return false; }
    let inner = t.trim_matches('|');
    let cells: Vec<&str> = inner.split('|').collect();
    !cells.is_empty() && cells.iter().all(|c| { let c = c.trim(); !c.is_empty() && c.contains('-') && c.chars().all(|ch| ch == '-' || ch == ':') })
}
fn render_table_lines(header: &str, rows: &[&str], width: usize, t: &Theme) -> Vec<(Vec<Seg>, Option<String>)> {
    let mut parsed: Vec<Vec<String>> = vec![split_table_row(header)];
    for r in rows { parsed.push(split_table_row(r)); }
    let ncols = parsed.iter().map(|r| r.len()).max().unwrap_or(0);
    if ncols == 0 { return Vec::new(); }
    for r in &mut parsed { while r.len() < ncols { r.push(String::new()); } }
    let mut col_w = vec![3usize; ncols];
    for r in &parsed { for (i, cell) in r.iter().enumerate() { col_w[i] = col_w[i].max(string_width(cell)); } }
    let max_total = width.max(12);
    let total_for = |ws: &[usize]| 1 + ws.iter().map(|w| w + 3).sum::<usize>();
    while total_for(&col_w) > max_total {
        let mut idx = 0usize; let mut best = 0usize;
        for (i, w) in col_w.iter().enumerate() { if *w > best { best = *w; idx = i; } }
        if best <= 1 { break; }
        col_w[idx] -= 1;
    }
    let box_style = Style::new().fg(&t.border);
    let border_line = |left: &str, mid: &str, right: &str| -> String {
        let mut s = left.to_string();
        for (i, w) in col_w.iter().enumerate() { if i > 0 { s.push_str(mid); } s.push_str(&"─".repeat(w + 2)); }
        s.push_str(right); s
    };
    let mut out: Vec<(Vec<Seg>, Option<String>)> = Vec::new();
    let mut border = |s: String, out: &mut Vec<(Vec<Seg>, Option<String>)>| out.push((vec![Seg { right: false, text: s, style: box_style.clone() }], None));
    border(border_line("┌", "┬", "┐"), &mut out);
    let push_row = |cells: &[String], header_row: bool, out: &mut Vec<(Vec<Seg>, Option<String>)>| {
        let wrapped: Vec<Vec<String>> = cells.iter().enumerate().map(|(i, c)| wrap_text(c, col_w[i].max(1))).collect();
        let h = wrapped.iter().map(|v| v.len()).max().unwrap_or(1).max(1);
        for li in 0..h {
            let mut segs = vec![Seg { right: false, text: "│".into(), style: box_style.clone() }];
            for ci in 0..ncols {
                let txt = wrapped[ci].get(li).cloned().unwrap_or_default();
                let pad = col_w[ci].saturating_sub(string_width(&txt));
                let style = if header_row { Style::new().fg(&t.text_strong).bold() } else { Style::new().fg(&t.text) };
                segs.push(Seg { right: false, text: format!(" {txt}{} ", " ".repeat(pad)), style });
                segs.push(Seg { right: false, text: "│".into(), style: box_style.clone() });
            }
            out.push((segs, None));
        }
    };
    push_row(&parsed[0], true, &mut out);
    border(border_line("├", "┼", "┤"), &mut out);
    for r in parsed.iter().skip(1) { push_row(r, false, &mut out); }
    border(border_line("└", "┴", "┘"), &mut out);
    out
}
fn format_markdown_lines(text: &str, width: usize, t: &Theme) -> Vec<(Vec<Seg>, Option<String>)> {
    let width = width.max(8); let mut out = Vec::new(); let mut in_code = false;
    let raw_lines: Vec<&str> = text.split('\n').collect();
    let mut li = 0usize;
    while li < raw_lines.len() {
        let raw = raw_lines[li]; let line = raw.trim_end_matches('\r');
        if line.trim_start().starts_with("```") { in_code = !in_code; li += 1; continue; }
        if in_code {
            for chunk in wrap_code_line(line, width.saturating_sub(2)) { out.push((vec![Seg { right: false, text: format!("  {chunk}"), style: Style::new().fg(&t.code_text) }], None)); }
            li += 1; continue;
        }
        // GFM table: header row followed by |---|---| separator row
        if line.contains('|') && li + 1 < raw_lines.len() && is_table_separator(raw_lines[li + 1]) {
            let header = line; li += 2;
            let mut rows: Vec<&str> = Vec::new();
            while li < raw_lines.len() {
                let r = raw_lines[li].trim_end_matches('\r');
                if r.trim().is_empty() || !r.contains('|') || is_table_separator(r) { break; }
                rows.push(raw_lines[li]); li += 1;
            }
            out.extend(render_table_lines(header, &rows, width, t));
            continue;
        }
        let trimmed = line.trim_end();
        if trimmed.is_empty() { out.push((vec![], None)); li += 1; continue; }
        if let Some(rest) = trimmed.strip_prefix("# ").or_else(|| trimmed.strip_prefix("## ")).or_else(|| trimmed.strip_prefix("### ")) {
            let clean = strip_inline(rest);
            for (i, l) in wrap_text(&clean, width.saturating_sub(2)).iter().enumerate() { out.push((vec![Seg { right: false, text: if i == 0 { format!("▌ {l}") } else { format!("  {l}") }, style: Style::new().fg(&t.text_strong).bold() }], None)); }
            li += 1; continue;
        }
        if trimmed == "---" || trimmed == "***" { out.push((vec![Seg { right: false, text: "─".repeat(width), style: Style::new().fg(&t.border) }], None)); li += 1; continue; }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            for l in wrap_text(&strip_inline(rest), width.saturating_sub(2)) { out.push((vec![Seg { right: false, text: format!("▎ {l}"), style: Style::new().fg(&t.muted).italic() }], None)); }
            li += 1; continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            let clean = strip_inline(rest);
            for (i, l) in wrap_text(&clean, width.saturating_sub(2)).iter().enumerate() { out.push((vec![Seg { right: false, text: if i == 0 { format!("• {l}") } else { format!("  {l}") }, style: Style::new().fg(&t.text) }], None)); }
            li += 1; continue;
        }
        if let Some((num, rest)) = numbered_prefix(trimmed) {
            let clean = strip_inline(rest);
            for (i, l) in wrap_text(&clean, width.saturating_sub(num.len() + 1)).iter().enumerate() { out.push((vec![Seg { right: false, text: if i == 0 { format!("{num} {l}") } else { format!("{}{l}", " ".repeat(num.len() + 1)) }, style: Style::new().fg(&t.text) }], None)); }
            li += 1; continue;
        }
        let clean = strip_inline(trimmed);
        for l in wrap_text(&clean, width) { out.push((vec![inline_segments(&l, t)], None)); }
        li += 1;
    }
    out
}
fn wrap_code_line(line: &str, width: usize) -> Vec<String> {
    if line.is_empty() { return vec![String::new()]; }
    if string_width(line) <= width { return vec![line.to_string()]; }
    let mut out = Vec::new(); let mut cur = String::new(); let mut cw = 0usize;
    for ch in line.chars() { let w = char_width(ch); if cw + w > width && cw > 0 { out.push(std::mem::take(&mut cur)); cw = 0; } cur.push(ch); cw += w; }
    if !cur.is_empty() { out.push(cur); } out
}
fn numbered_prefix(line: &str) -> Option<(String, &str)> {
    let mut digits = 0; for c in line.chars() { if c.is_ascii_digit() { digits += 1; } else { break; } }
    if digits > 0 && line[digits..].starts_with(". ") { return Some((line[..digits + 1].to_string(), &line[digits + 2..])); }
    None
}
fn strip_inline(text: &str) -> String {
    let mut s = text.to_string();
    if let Ok(re) = regex::Regex::new(r"\[([^\]]+)\]\(([^)]+)\)") { s = re.replace_all(&s, "$1").into_owned(); }
    s.replace("**", "").replace('`', "").replace("__", "")
}
fn inline_segments(line: &str, t: &Theme) -> Seg {
    let mut style = Style::new().fg(&t.text);
    if line.contains('`') { style = style.fg(&t.code_text); }
    Seg { right: false, text: line.to_string(), style }
}
fn spinner(tick: u64) -> &'static str { const S: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]; S[(tick as usize) % S.len()] }
fn mode_color(t: &Theme, mode: &str) -> String { match mode { "plan" => t.purple.clone(), "suggest" => t.amber.clone(), "full-auto" => t.red.clone(), _ => t.accent.clone() } }
fn compact_cwd(cwd: &str, home: &str, max_width: usize) -> String {
    let mut text = cwd.to_string();
    if !home.is_empty() && text.starts_with(home) { text = format!("~{}", &text[home.len()..]); }
    if text.chars().count() > max_width { let keep = max_width.saturating_sub(1); text = format!("…{}", text.chars().skip(text.chars().count() - keep).collect::<String>()); }
    if text.is_empty() { "~".into() } else { text }
}
fn help_lines() -> Vec<String> {
    vec![
        "Keyboard".into(), "  Enter          send prompt / confirm".into(), "  Shift+Tab      cycle approval mode (plan → suggest → auto-edit → full-auto)".into(), "  Tab            completion in popups (never switches mode)".into(), "  Esc            cancel running turn / close popup / clear input".into(), "  Ctrl+N         new session".into(), "  Ctrl+K         session manager (n new · d delete · f fork · / search)".into(), "  Ctrl+P         model deck".into(), "  Ctrl+G         Context Tide ledger".into(), "  Ctrl+Y         cycle palette".into(), "  Ctrl+C         cancel turn, then quit".into(), "  PgUp/PgDn      scroll transcript".into(), "  Mouse          click + New session · click cards, groups or thinking lines · wheel scrolls".into(), String::new(),
        "Slash commands".into(), "  /model /provider /sessions /tree /new /fork /rename /archive /delete".into(), "  /context /thinking /compact /rewind /theme /image /prompt /mcp /ext".into(), "  /memory /remember /tasks /agents /workflows /goal /status".into(), "  /help /trust /update /copy /export /quit".into(), String::new(),
        "Context Tide tiers".into(), "  frozen spine → reasoning burn → duplicate collapse → evidence capsule".into(), "  → warm-prefix hold → rolling checkpoint → extractive fallback".into(),
    ]
}
fn summarize_tool_args(name: &str, args: &Value) -> String {
    let clip = |v: &str, n: usize| { let flat = v.split_whitespace().collect::<Vec<_>>().join(" "); if flat.chars().count() > n { format!("{}…", flat.chars().take(n - 1).collect::<String>()) } else { flat } };
    let s = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");
    match name {
        "bash" => format!("$ {}", clip(s("command"), 100)),
        "read_file" => format!("{}{}", s("path"), if args.get("start_line").is_some() { format!(":{}", args["start_line"]) } else { String::new() }),
        "write_file" => format!("{} · +{} lines", s("path"), s("content").split('\n').count()),
        "edit_file" => format!("{}{}", s("path"), if args.get("replace_all").and_then(Value::as_bool).unwrap_or(false) { " · replace all" } else { "" }),
        "glob" => format!("{}{}", s("pattern"), if s("path").is_empty() { String::new() } else { format!(" in {}", s("path")) }),
        "grep" => format!("/{}/{}{}", clip(s("pattern"), 48), if s("include").is_empty() { String::new() } else { format!(" · {}", s("include")) }, if s("path").is_empty() { String::new() } else { format!(" in {}", s("path")) }),
        "list_dir" => if s("path").is_empty() { ".".into() } else { s("path").into() },
        "evidence_recall" => format!("{}{}", s("id"), if s("query").is_empty() { String::new() } else { format!(" · /{}/", clip(s("query"), 40)) }),
        "update_plan" => format!("{} steps", args.get("items").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0)),
        "memory_write" => format!("{} · {}", if s("scope").is_empty() { "auto" } else { s("scope") }, clip(s("content"), 64)),
        "memory_read" => if s("query").is_empty() { "all entries".into() } else { format!("query \"{}\"", clip(s("query"), 50)) },
        "agent" => format!("{} · {}", if s("role").is_empty() { "general" } else { s("role") }, clip(s("prompt"), 70)),
        "task_output" | "task_stop" => s("task_id").to_string(),
        "web_fetch" => clip(s("url"), 100),
        "web_search" => clip(s("query"), 100),
        "skill_read" => s("name").to_string(),
        "read_image" => format!("{} · vision", s("path")),
        "ocr_document" => format!("{}{}", s("path"), if s("pages").is_empty() { String::new() } else { format!(" · pages {}", s("pages")) }),
        "mcp_read_resource" => clip(s("uri"), 80),
        "mcp_list_resources" => if s("server").is_empty() { "all servers".into() } else { format!("server {}", s("server")) },
        "workflow_run" => format!("{} · {}", s("name"), clip(s("task"), 60)),
        _ => clip(&args.to_string(), 90),
    }
}

// ── tool cards / thinking display ───────────────────────────────────────
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolFamily { Run, Read, Find, Write, Other }

fn tool_family(name: &str) -> ToolFamily {
    match name {
        "bash" | "task_output" | "task_stop" | "agent" | "workflow_run" => ToolFamily::Run,
        "read_file" | "read_image" | "ocr_document" | "memory_read" | "skill_read" | "mcp_read_resource" | "evidence_recall" => ToolFamily::Read,
        "grep" | "glob" | "list_dir" | "mcp_list_resources" => ToolFamily::Find,
        "write_file" | "edit_file" | "memory_write" | "update_plan" => ToolFamily::Write,
        _ => ToolFamily::Other,
    }
}
fn explore_kind(name: &str) -> Option<&'static str> {
    match name {
        "read_file" | "read_image" | "ocr_document" | "memory_read" | "skill_read" | "mcp_read_resource" | "evidence_recall" => Some("read"),
        "grep" | "glob" => Some("search"),
        "list_dir" | "mcp_list_resources" => Some("list"),
        _ => None,
    }
}
fn is_explore_tool(name: &str) -> bool { explore_kind(name).is_some() }
fn tool_verb(name: &str) -> Option<&'static str> {
    match name {
        "bash" => Some("Run"),
        "read_file" | "read_image" | "ocr_document" | "memory_read" | "skill_read" | "mcp_read_resource" | "evidence_recall" => Some("Read"),
        "write_file" | "memory_write" => Some("Write"),
        "edit_file" => Some("Patch"),
        "grep" => Some("Search"),
        "glob" | "list_dir" | "mcp_list_resources" => Some("Find"),
        "web_fetch" => Some("Fetch"),
        "web_search" => Some("Web"),
        "agent" => Some("Agent"),
        "workflow_run" => Some("Workflow"),
        "task_output" => Some("Output"),
        "task_stop" => Some("Stop"),
        "update_plan" => Some("Plan"),
        _ => None,
    }
}
fn tool_title(name: &str) -> String {
    if let Some(v) = tool_verb(name) { return v.to_string(); }
    if let Some(rest) = name.strip_prefix("mcp__") {
        if let Some((server, tool)) = rest.split_once("__") { return format!("mcp·{server}:{tool}"); }
    }
    name.to_string()
}
fn tool_accent<'a>(name: &str, t: &'a Theme) -> &'a str {
    match name {
        "bash" => &t.amber,
        "agent" | "workflow_run" | "task_output" | "task_stop" => &t.gold,
        "read_file" | "read_image" | "ocr_document" | "memory_read" | "skill_read" | "mcp_read_resource" | "evidence_recall" => &t.cyan,
        "grep" | "glob" | "list_dir" | "mcp_list_resources" => &t.purple,
        "write_file" | "edit_file" | "memory_write" => &t.green,
        "web_fetch" | "web_search" => &t.accent2,
        _ => &t.accent,
    }
}
fn next_visible_block(blocks: &[Block], from: usize) -> Option<(usize, &Block)> {
    blocks.get(from).map(|b| (from, b))
}
fn strip_emphasis(text: &str) -> String {
    if !text.contains("**") { return text.to_string(); }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            let prev_ok = i == 0 || { let p = chars[i - 1]; !(p.is_alphanumeric() || p == '*' || p == '/') };
            let next_ok = i + 2 < chars.len() && !chars[i + 2].is_whitespace() && chars[i + 2] != '*';
            if prev_ok && next_ok {
                let mut close = None;
                let mut j = i + 2;
                let mut count = 0usize;
                while j + 1 < chars.len() && count < 200 {
                    if chars[j] == '\n' || chars[j] == '*' && !(chars[j + 1] == '*' && j > i + 2 && !chars[j - 1].is_whitespace()) { break; }
                    if chars[j] == '*' && chars[j + 1] == '*' {
                        let after_ok = j + 2 >= chars.len() || { let n = chars[j + 2]; !(n.is_alphanumeric() || n == '*') };
                        if j > i + 2 && !chars[j - 1].is_whitespace() && after_ok { close = Some(j); break; }
                    }
                    j += 1; count += 1;
                }
                if let Some(end) = close {
                    for c in &chars[i + 2..end] { out.push(*c); }
                    i = end + 2;
                    continue;
                }
            }
        }
        out.push(chars[i]); i += 1;
    }
    out
}
fn thinking_display_lines(text: &str) -> Vec<String> {
    text.lines().map(|line| strip_emphasis(line.trim_end())).filter(|line| !line.trim().is_empty()).map(|line| line.to_string()).collect()
}
fn thinking_summary_line(reasoning: &str, elapsed_ms: Option<u64>, t: &Theme) -> TLine {
    let mut meta = Vec::new();
    if let Some(ms) = elapsed_ms { if ms > 0 { meta.push(format_duration(ms as f64)); } }
    meta.push(format!("{} lines", thinking_display_lines(reasoning).len()));
    meta.push(format!("{} chars", reasoning.chars().count()));
    TLine {
        bg: None,
        segs: vec![
            Seg { right: false, text: "✶".into(), style: Style::new().fg(&t.purple).bold() },
            Seg { right: false, text: " HAR · Thought".into(), style: Style::new().fg(&t.accent).bold() },
            Seg { right: false, text: format!(" · {}", meta.join(" · ")), style: Style::new().fg(&t.muted) },
        ],
    }
}
fn render_thinking_inline(reasoning: &str, width: usize, t: &Theme) -> Vec<TLine> {
    let display = thinking_display_lines(reasoning);
    let mut lines = Vec::new();
    if display.is_empty() {
        lines.push(TLine {
            bg: None,
            segs: vec![
                Seg { right: false, text: "│ ".into(), style: Style::new().fg(&t.purple) },
                Seg { right: false, text: "(empty)".into(), style: Style::new().fg(&t.muted).italic() },
            ],
        });
        return lines;
    }
    const MAX_LINES: usize = 160;
    for line in display.iter().take(MAX_LINES) {
        for part in wrap_text(line, width.saturating_sub(4)) {
            lines.push(TLine {
                bg: None,
                segs: vec![
                    Seg { right: false, text: "│ ".into(), style: Style::new().fg(&t.purple) },
                    Seg { right: false, text: part, style: Style::new().fg(&t.muted).italic() },
                ],
            });
        }
    }
    if display.len() > MAX_LINES {
        lines.push(TLine {
            bg: None,
            segs: vec![
                Seg { right: false, text: "│ ".into(), style: Style::new().fg(&t.purple) },
                Seg { right: false, text: format!("… +{} more lines", display.len() - MAX_LINES), style: Style::new().fg(&t.faint).italic() },
            ],
        });
    }
    lines
}
fn bash_command_text(summary: &str) -> String {
    summary.trim().trim_start_matches('$').trim().to_string()
}
fn is_collapsible_bash_command(summary: &str) -> bool {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let command = bash_command_text(summary);
    if command.is_empty() || command.chars().count() > 200 { return false; }
    let re = RE.get_or_init(|| regex::Regex::new(r"(?i)(>[&>]*(?:\s|$)|\b(rm|cp|mv|mkdir|rmdir|touch|chmod|chown|ln|tee|dd)\b|\bgit\s+(commit|push|pull|checkout|merge|rebase|reset|cherry-pick|revert|apply)\b|\b(npm|yarn|pnpm|bun)\s+(install|ci|publish|uninstall|remove|add)\b|\bsed\s+(-i|--in-place)\b|\bfind\s+.*(-delete|-exec|-ok)\b|\bmake\b|\btsc\s+(--build|-b)\b)").unwrap());
    !re.is_match(&command)
}
fn tool_output_style(line: &str, is_error: bool, t: &Theme) -> Style {
    if is_error { return Style::new().fg(&t.red); }
    let lt = line.trim_start();
    if lt.starts_with("+++") || lt.starts_with("---") || lt.starts_with("@@") { Style::new().fg(&t.cyan).bold() }
    else if lt.starts_with('+') { Style::new().fg(&t.green) }
    else if lt.starts_with('-') { Style::new().fg(&t.red) }
    else if lt.starts_with("warning") || lt.starts_with("warn:") { Style::new().fg(&t.amber) }
    else if lt.starts_with("error") || lt.starts_with("Error") || lt.starts_with("FAIL") || lt.contains("FAILED") || lt.starts_with("panicked") { Style::new().fg(&t.red) }
    else if lt.contains("test result: ok") || lt.starts_with("ok ") || lt.starts_with("passed") || lt.contains("... ok") { Style::new().fg(&t.green) }
    else { Style::new().fg(&t.muted) }
}
fn tool_body_line(first: bool, text: String, style: Style, t: &Theme) -> TLine {
    TLine {
        bg: None,
        segs: vec![
            Seg { right: false, text: if first { "⎿  ".into() } else { "   ".into() }, style: Style::new().fg(&t.faint) },
            Seg { right: false, text, style },
        ],
    }
}
fn append_tool_meta(line: &mut TLine, meta: Option<&str>, t: &Theme) {
    if let Some(meta) = meta {
        line.segs.push(Seg { right: false, text: format!("    {meta}"), style: Style::new().fg(&t.muted) });
    }
}
fn tool_truncation_line(omitted: usize, meta: Option<&str>, first: bool, t: &Theme) -> TLine {
    let mut line = TLine {
        bg: None,
        segs: vec![
            Seg { right: false, text: if first { "⎿  ".into() } else { "   ".into() }, style: Style::new().fg(&t.faint) },
            Seg { right: false, text: format!("… +{omitted} lines"), style: Style::new().fg(&t.accent2).italic() },
        ],
    };
    append_tool_meta(&mut line, meta, t);
    line
}
fn split_bash_meta(clean: &str) -> (String, Option<String>) {
    let (body, last) = match clean.rfind('\n') { Some(i) => (&clean[..i], &clean[i + 1..]), None => ("", clean) };
    let is_meta = last.ends_with(']') && (last.starts_with("[exit ") || last.starts_with("[signal ") || last.starts_with("[timed out") || last.starts_with("[sandbox "));
    if is_meta {
        (body.trim_end_matches('\n').trim_end().to_string(), Some(last.to_string()))
    } else {
        (clean.to_string(), None)
    }
}
fn tool_header_line(name: &str, object: &str, status: &str, elapsed_ms: Option<u64>, width: usize, tick: u64, t: &Theme) -> TLine {
    let running = status == "running";
    let failed = status != "done" && status != "running" && status != "aborted";
    let (glyph, glyph_color) = if running { (spinner(tick).to_string(), &t.accent2) }
        else if failed { ("✗".into(), &t.red) }
        else if status == "aborted" { ("■".into(), &t.amber) }
        else { ("✓".into(), &t.green) };
    let label = if running { "running" } else if failed { "failed" } else if status == "aborted" { "aborted" } else { "done" };
    let status_color = if running { &t.accent2 } else if failed { &t.red } else if status == "aborted" { &t.amber } else { &t.green };
    let title = tool_title(name);
    let accent = tool_accent(name, t);
    let clean_obj = if name == "bash" { bash_command_text(object) } else { object.trim().to_string() };
    let mut suffix = format!(" · {label}");
    if let Some(ms) = elapsed_ms { if ms > 0 || !running { suffix.push(' '); suffix.push_str(&format_duration(ms as f64)); } }
    let prefix_w = string_width(&glyph) + 1 + string_width(&title) + if clean_obj.is_empty() { 0 } else { 2 };
    let suffix_w = string_width(&suffix);
    let obj_budget = width.saturating_sub(prefix_w + suffix_w + 1);
    let clipped_obj = if clean_obj.is_empty() || obj_budget == 0 { String::new() } else { truncate_width(&clean_obj, obj_budget) };
    let mut segs = vec![
        Seg { right: false, text: glyph, style: Style::new().fg(glyph_color).bold() },
        Seg { right: false, text: " ".into(), style: Style::new() },
        Seg { right: false, text: title, style: Style::new().fg(accent).bold() },
    ];
    if !clipped_obj.is_empty() { segs.push(Seg { right: false, text: "  ".into(), style: Style::new() }); segs.push(Seg { right: false, text: clipped_obj, style: Style::new().fg(&t.muted) }); }
    segs.push(Seg { right: false, text: suffix, style: Style::new().fg(status_color) });
    TLine { segs, bg: None }
}
fn strip_duplicate_fetch_url(output: &str, args_summary: &str) -> String {
    let requested = args_summary.trim();
    if let Some(first) = output.lines().next() {
        if let Some(url) = first.strip_prefix("URL: ") {
            let url = url.trim();
            let same = url == requested || (requested.ends_with('…') && url.starts_with(requested.trim_end_matches('…')));
            if same {
                return output.lines().skip(1).collect::<Vec<_>>().join("\n");
            }
        }
    }
    output.to_string()
}
fn render_tool_card(name: &str, args_summary: &str, output: &str, status: &str, duration_ms: Option<u64>, started_at: u64, now: u64, tick: u64, expanded: bool, width: usize, t: &Theme) -> Vec<TLine> {
    let running = status == "running";
    let is_error = status != "done" && status != "running" && status != "aborted";
    let elapsed = if running { Some(now.saturating_sub(started_at)) } else { duration_ms };
    let mut lines = vec![tool_header_line(name, args_summary, status, elapsed, width, tick, t)];
    let clean = strip_ansi(output).trim_end_matches('\n').to_string();
    let clean = if name == "web_fetch" { strip_duplicate_fetch_url(&clean, args_summary) } else { clean };
    if clean.is_empty() { return lines; }
    let all: Vec<&str> = clean.lines().collect();
    let text_width = width.saturating_sub(4);
    if expanded {
        const MAX_EXPANDED: usize = 240;
        let max = all.len().min(MAX_EXPANDED);
        for (i, line) in all.iter().take(max).enumerate() {
            lines.push(tool_body_line(i == 0, truncate_width(line, text_width), tool_output_style(line, is_error, t), t));
        }
        if all.len() > max {
            lines.push(tool_body_line(false, format!("… +{} lines (full output via /export)", all.len() - max), Style::new().fg(&t.faint).italic(), t));
        }
        return lines;
    }
    let (body, meta) = if name == "bash" {
        let (body, meta) = split_bash_meta(&clean);
        (if body.is_empty() { Vec::new() } else { body.lines().map(String::from).collect() }, meta)
    } else {
        (all.iter().map(|l| l.to_string()).collect(), None)
    };
    if is_error {
        let max = 4usize;
        let omitted = body.len().saturating_sub(max);
        let mut first = true;
        if omitted > 0 {
            lines.push(tool_truncation_line(omitted, meta.as_deref(), first, t));
            first = false;
        }
        if body.is_empty() {
            if let Some(meta) = &meta { lines.push(tool_body_line(first, meta.clone(), Style::new().fg(&t.red), t)); }
            return lines;
        }
        for (idx, line) in body[omitted..].iter().enumerate() {
            let mut tl = tool_body_line(first, truncate_width(line, text_width), Style::new().fg(&t.red), t);
            if omitted == 0 && idx + 1 == body.len() { append_tool_meta(&mut tl, meta.as_deref(), t); }
            lines.push(tl);
            first = false;
        }
        return lines;
    }
    match tool_family(name) {
        ToolFamily::Read | ToolFamily::Find => lines,
        ToolFamily::Run => {
            let max = 2usize;
            let omitted = body.len().saturating_sub(max);
            if omitted > 0 {
                // Collapsed Run cards keep only the truncation line and metadata;
                // the raw tail stays hidden until the card is expanded.
                lines.push(tool_truncation_line(omitted, meta.as_deref(), true, t));
                return lines;
            }
            if body.is_empty() {
                if let Some(meta) = &meta { lines.push(tool_body_line(true, meta.clone(), Style::new().fg(&t.muted), t)); }
                return lines;
            }
            for (idx, line) in body.iter().enumerate() {
                let mut tl = tool_body_line(idx == 0, truncate_width(line, text_width), tool_output_style(line, false, t), t);
                if idx + 1 == body.len() { append_tool_meta(&mut tl, meta.as_deref(), t); }
                lines.push(tl);
            }
            lines
        }
        _ => {
            let max = 2usize;
            if all.len() <= max {
                for (i, line) in all.iter().enumerate() {
                    lines.push(tool_body_line(i == 0, truncate_width(line, text_width), tool_output_style(line, false, t), t));
                }
            } else {
                for (i, line) in all.iter().take(max).enumerate() {
                    lines.push(tool_body_line(i == 0, truncate_width(line, text_width), tool_output_style(line, false, t), t));
                }
                lines.push(tool_body_line(false, format!("… +{} lines", all.len() - max), Style::new().fg(&t.accent2).italic(), t));
            }
            lines
        }
    }
}
#[derive(Default)]
struct GroupStats { done: usize, failed: usize, pending: usize, elapsed_ms: u64 }
fn group_stats(indices: &[usize], blocks: &[Block], now: u64) -> GroupStats {
    let mut st = GroupStats::default();
    let mut started_min = u64::MAX;
    let mut end_max = 0u64;
    let mut sum = 0u64;
    for idx in indices {
        if let Some(Block::Tool { status, duration_ms, started_at, .. }) = blocks.get(*idx) {
            match status.as_str() { "running" => st.pending += 1, "failed" => st.failed += 1, _ => st.done += 1 }
            if let Some(d) = duration_ms {
                sum += *d;
                if *started_at > 0 { started_min = started_min.min(*started_at); end_max = end_max.max(started_at.saturating_add(*d)); }
            } else if status == "running" && *started_at > 0 {
                started_min = started_min.min(*started_at);
                end_max = end_max.max(now);
            }
        }
    }
    st.elapsed_ms = if started_min != u64::MAX && end_max > started_min { end_max - started_min } else { sum };
    st
}
fn group_glyph<'a>(st: &GroupStats, tick: u64, t: &'a Theme) -> (String, &'a str) {
    if st.pending > 0 { (spinner(tick).to_string(), &t.accent2) }
    else if st.failed > 0 { ("✗".into(), &t.red) }
    else { ("✓".into(), &t.green) }
}
fn bash_group_summary(indices: &[usize], blocks: &[Block], now: u64, tick: u64, t: &Theme) -> TLine {
    let st = group_stats(indices, blocks, now);
    let (glyph, color) = group_glyph(&st, tick, t);
    let completed = st.done + st.failed;
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let mut segs = vec![
        Seg { right: false, text: glyph, style: Style::new().fg(color).bold() },
        Seg { right: false, text: " ".into(), style: Style::new() },
    ];
    if st.pending > 0 && completed == 0 {
        segs.push(Seg { right: false, text: "Running ".into(), style: Style::new().fg(&t.muted) });
        segs.push(Seg { right: false, text: format!("{} shell command{}", st.pending, plural(st.pending)), style: Style::new().fg(&t.accent2).bold() });
    } else {
        segs.push(Seg { right: false, text: "Ran ".into(), style: Style::new().fg(&t.muted) });
        segs.push(Seg { right: false, text: format!("{completed} shell command{}", plural(completed)), style: Style::new().fg(&t.amber).bold() });
        if st.failed > 0 { segs.push(Seg { right: false, text: format!(" · {} failed", st.failed), style: Style::new().fg(&t.red) }); }
        if st.pending > 0 { segs.push(Seg { right: false, text: format!(" · {} pending", st.pending), style: Style::new().fg(&t.amber) }); }
    }
    if st.elapsed_ms > 0 { segs.push(Seg { right: false, text: format!(" · {}", format_duration(st.elapsed_ms as f64)), style: Style::new().fg(&t.faint) }); }
    TLine { segs, bg: None }
}
fn explore_group_summary(indices: &[usize], blocks: &[Block], now: u64, tick: u64, t: &Theme) -> TLine {
    let st = group_stats(indices, blocks, now);
    let (glyph, color) = group_glyph(&st, tick, t);
    let mut reads = 0usize; let mut searches = 0usize; let mut lists = 0usize;
    for idx in indices {
        if let Some(Block::Tool { name, .. }) = blocks.get(*idx) {
            match explore_kind(name) { Some("read") => reads += 1, Some("search") => searches += 1, Some("list") => lists += 1, _ => {} }
        }
    }
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let mut segs = vec![
        Seg { right: false, text: glyph, style: Style::new().fg(color).bold() },
        Seg { right: false, text: " ".into(), style: Style::new() },
    ];
    let mut parts: Vec<(String, String)> = Vec::new();
    if searches > 0 { parts.push((format!("Searched {} pattern{}", searches, plural(searches)), t.purple.clone())); }
    if reads > 0 { parts.push((format!("Read {} file{}", reads, plural(reads)), t.cyan.clone())); }
    if lists > 0 { parts.push((format!("Listed {} dir{}", lists, plural(lists)), t.cyan.clone())); }
    if st.pending > 0 { parts.push((format!("{} pending", st.pending), t.amber.clone())); }
    if parts.is_empty() { parts.push(("…".into(), t.muted.clone())); }
    for (i, (text, color)) in parts.iter().enumerate() {
        if i > 0 { segs.push(Seg { right: false, text: " · ".into(), style: Style::new().fg(&t.faint) }); }
        segs.push(Seg { right: false, text: text.clone(), style: Style::new().fg(color).bold() });
    }
    if st.elapsed_ms > 0 { segs.push(Seg { right: false, text: format!(" · {}", format_duration(st.elapsed_ms as f64)), style: Style::new().fg(&t.faint) }); }
    TLine { segs, bg: None }
}

fn transcript_from_messages(messages: &[Message], stats: &Value) -> Vec<Block> {
    let mut blocks = Vec::new(); let mut i = 0usize; let mut seq = 0usize; let mut assistant_seq = 0usize;
    let stat_list = stats.as_array().cloned().unwrap_or_default();
    while i < messages.len() {
        let m = &messages[i];
        if m.role == "user" {
            let text = content_to_text(&m.content);
            let images = content_parts(&m.content).iter().filter(|p| p.kind == "image").count();
            blocks.push(Block::User { text, clock: None, images }); i += 1; continue;
        }
        if m.role == "assistant" {
            let text = m.text(); let reasoning = m.reasoning_content.clone().unwrap_or_default();
            let calls = m.tool_calls.clone().unwrap_or_default();
            let has_tools = !calls.is_empty();
            if !text.trim().is_empty() || !reasoning.trim().is_empty() {
                let stat = stat_list.get(assistant_seq).cloned();
                assistant_seq += 1;
                let usage = stat.as_ref().and_then(|s| Some(AssistantUsage { input_tokens: s.get("inputTokens").and_then(Value::as_u64).unwrap_or(0), output_tokens: s.get("outputTokens").and_then(Value::as_u64).unwrap_or(0), reasoning_tokens: s.get("reasoningTokens").and_then(Value::as_u64).unwrap_or(0), cache_hit_rate: s.get("cacheHitRate").and_then(Value::as_f64).unwrap_or(0.0) }));
                let latency_ms = stat.as_ref().and_then(|s| s.get("latencyMs").and_then(Value::as_u64));
                let ttft_ms = stat.as_ref().and_then(|s| s.get("ttftMs").and_then(Value::as_u64));
                blocks.push(Block::Assistant { text, reasoning, latency_ms, ttft_ms, usage, resumed: true });
            } else if has_tools { assistant_seq += 1; }
            i += 1;
            let mut pending: Vec<(String, String, String)> = Vec::new();
            while i < messages.len() && messages[i].role == "tool" {
                pending.push((messages[i].tool_call_id.clone().unwrap_or_default(), messages[i].name.clone().unwrap_or_else(|| "tool".into()), messages[i].text()));
                i += 1;
            }
            let mut used = vec![false; pending.len()];
            for call in calls {
                let name = call.function.name.clone();
                let raw_args = call.function.arguments.clone();
                let args_val: Value = serde_json::from_str(&raw_args).unwrap_or_else(|_| json!({}));
                let args_summary = summarize_tool_args(&name, &args_val);
                let mut match_idx = None;
                for (idx, (id, pname, _)) in pending.iter().enumerate() { if !used[idx] && !call.id.is_empty() && id == &call.id { match_idx = Some(idx); break; } }
                if match_idx.is_none() { for (idx, (_, pname, _)) in pending.iter().enumerate() { if !used[idx] && (pname == &name || pname.is_empty()) { match_idx = Some(idx); break; } } }
                let (output, status) = if let Some(idx) = match_idx { used[idx] = true; let out = pending[idx].2.clone(); let ok = !out.trim_start().starts_with("Error:"); (out, if ok { "done".into() } else { "failed".into() }) } else { ("[no tool result was recorded]".into(), "failed".into()) };
                seq += 1;
                blocks.push(Block::Tool { id: format!("resumed_{seq}_{}", call.id), name, args_summary, output, status, duration_ms: None, started_at: 0, expanded: false });
            }
            for (idx, (id, name, output)) in pending.into_iter().enumerate() { if used[idx] { continue; } seq += 1; let status = if output.trim_start().starts_with("Error:") { "failed" } else { "done" }; blocks.push(Block::Tool { id: format!("resumed_{seq}_{id}"), name, args_summary: String::new(), output, status: status.into(), duration_ms: None, started_at: 0, expanded: false }); }
            continue;
        }
        if m.role == "tool" {
            seq += 1; let output = m.text(); let name = m.name.clone().unwrap_or_else(|| "tool".into()); let status = if output.trim_start().starts_with("Error:") { "failed" } else { "done" };
            blocks.push(Block::Tool { id: format!("resumed_{seq}_{}", m.tool_call_id.clone().unwrap_or_default()), name, args_summary: String::new(), output, status: status.into(), duration_ms: None, started_at: 0, expanded: false });
        }
        i += 1;
    }
    blocks
}
fn copy_to_clipboard(text: &str) -> bool {
    #[cfg(target_os = "macos")] let (cmd, args): (&str, Vec<&str>) = ("pbcopy", vec![]);
    #[cfg(target_os = "linux")] let (cmd, args): (&str, Vec<&str>) = ("wl-copy", vec![]);
    #[cfg(target_os = "windows")] let (cmd, args): (&str, Vec<&str>) = ("clip", vec![]);
    let Ok(mut child) = std::process::Command::new(cmd).args(&args).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() else { return false; };
    if let Some(mut stdin) = child.stdin.take() { let _ = stdin.write_all(text.as_bytes()); }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

// Giant logo (original 63-column block wordmark)
const GLYPHS: [[&str; 9]; 8] = [
    ["█     █", "█     █", "█     █", "███████", "███████", "█     █", "█     █", "█     █", "█     █"],
    [" █████ ", "██   ██", "█     █", "█     █", "███████", "███████", "█     █", "█     █", "█     █"],
    ["██████ ", "█     █", "█     █", "█     █", "██████ ", "█  █   ", "█   █  ", "█    █ ", "█     █"],
    ["   █   ", " █ █ █ ", "  ███  ", "███████", "  ███  ", " █ █ █ ", "   █   ", "       ", "       "],
    ["██████ ", "█     █", "█     █", "█     █", "█     █", "█     █", "█     █", "█     █", "██████ "],
    ["███████", "█     █", "█      ", "██████ ", "█     █", "█      ", "█      ", "█     █", "███████"],
    ["███████", "█     █", "█      ", "██████ ", "█     █", "█      ", "█      ", "█     █", "███████"],
    ["██████ ", "█     █", "█     █", "██████ ", "█      ", "█      ", "█      ", "█      ", "█      "],
];
pub const BIG_LOGO_WIDTH: usize = 8 * 7 + 7;
pub const BIG_LOGO_HEIGHT: usize = 9;
fn big_logo_rows(theme: &Theme) -> Vec<Vec<(String, Style)>> {
    let mut rows = Vec::new();
    let colors = [&theme.accent, &theme.accent, &theme.accent2, &theme.gold, &theme.accent, &theme.accent2, &theme.accent2, &theme.accent2];
    for r in 0..BIG_LOGO_HEIGHT {
        let mut segs = Vec::new();
        for (i, glyph) in GLYPHS.iter().enumerate() { if i > 0 { segs.push((" ".to_string(), Style::new())); } segs.push((glyph[r].to_string(), Style::new().fg(colors[i]).bold())); }
        rows.push(segs);
    }
    rows
}

// ── interactive loop ────────────────────────────────────────────────────
struct TerminalGuard;
impl TerminalGuard {
    fn enter() -> std::io::Result<Self> {
        terminal::enable_raw_mode()?;
        let mut out = std::io::stdout();
        crossterm::execute!(out, crossterm::terminal::EnterAlternateScreen, event::EnableMouseCapture, event::EnableBracketedPaste)?;
        // Keep the real terminal cursor at the input caret so IME preedit
        // (pinyin composition) stays visible. DECSCUSR=6 is a steady bar:
        // the render loop blinks it with cursor show/hide so the blink works
        // even when the terminal disables native cursor blinking. OSC 12 sets
        // its color to the theme accent where supported.
        //
        // Autowrap stays disabled for the whole full-screen session: frames
        // move rows with explicit CRLF and every row is painted to an exact
        // cell grid, while terminal-drawn IME preedit must never wrap past
        // the right margin and create a phantom line below the composer.
        out.write_all(b"\x1b[?7l\x1b[?25l\x1b[6 q\x1b]12;#3ce6c4\x07")?;
        out.flush()?;
        Ok(Self)
    }
}
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let mut out = std::io::stdout();
        let _ = out.write_all(b"\x1b[0 q\x1b]112\x07\x1b[?7h\x1b[?25h");
        let _ = out.flush();
        let _ = crossterm::execute!(out, event::DisableBracketedPaste, event::DisableMouseCapture, crossterm::terminal::LeaveAlternateScreen, crossterm::cursor::Show);
        let _ = terminal::disable_raw_mode();
    }
}
pub async fn run_tui(options: HostOptions, launch: TuiLaunchOptions) -> Result<i32> {
    let host = Host::create(options).await?;
    let (cols, rows) = terminal::size().unwrap_or((108, 32));
    let env: BTreeMap<String, String> = std::env::vars().collect();
    let init = TuiInit { cols: cols as usize, rows: rows as usize, color_mode: Some(resolve_color_mode(&env)), ..Default::default() };
    let mut app = TuiApp::create(host.clone(), launch, init).await?;
    // update check each launch, non-blocking
    let update_slot: Arc<std::sync::Mutex<Option<UpdateInfo>>> = Arc::new(std::sync::Mutex::new(None));
    let slot_clone = update_slot.clone();
    tokio::spawn(async move { let info = crate::update::check_for_update().await; if info.update_available { *slot_clone.lock().unwrap() = Some(info); } });
    let _guard = TerminalGuard::enter().map_err(|e| HarDeepError::new(format!("terminal setup failed: {e}")))?;
    let mut last_size = (cols as usize, rows as usize);
    let mut last_frame = String::new();
    let mut last_cursor: Option<(usize, usize)> = None;
    let mut last_anchor: Option<(usize, usize)> = None;
    app.force_redraw = true;
    loop {
        if let Some(info) = update_slot.lock().unwrap().take() { app.set_update_available(info); }
        // drain host events
        app.tick().await;
        if let Some((x, y)) = app.pending_mouse_click.take() {
            app.handle_mouse_click(x, y).await;
        }
        if app.exited { break; }
        let mut drained = 0usize;
        loop {
            let wait = if drained == 0 { Duration::from_millis(30) } else { Duration::ZERO };
            if !event::poll(wait).unwrap_or(false) { break; }
            match event::read() {
                Ok(Event::Key(ke)) => { if ke.kind == KeyEventKind::Press || ke.kind == KeyEventKind::Repeat { if let Some(k) = map_key(ke) { let _ = app.handle_key(k).await; } } }
                Ok(Event::Mouse(me)) => app.handle_mouse_event(me),
                Ok(Event::Paste(text)) => { let _ = app.handle_key(TuiKey::paste(&text)).await; }
                Ok(Event::Resize(c, r)) => { app.cols = c as usize; app.rows = r as usize; app.force_redraw = true; }
                _ => {}
            }
            drained += 1;
            if app.exited || drained >= 64 { break; }
        }
        let (c, r) = terminal::size().unwrap_or((cols, rows));
        if (c as usize, r as usize) != last_size { last_size = (c as usize, r as usize); app.cols = last_size.0; app.rows = last_size.1; app.force_redraw = true; }
        if app.force_redraw || app.running || app.streaming.is_some() || app.update_prompt.is_some() {
            let screen = app.render_screen(app.cols.max(20), app.rows.max(6));
            let frame = screen.to_ansi(&app.color_mode);
            let cursor = screen.cursor;
            let anchor = screen.cursor_anchor;
            if frame != last_frame || cursor != last_cursor || anchor != last_anchor {
                // Single atomic write with terminal sync and autowrap disabled:
                // a glyph-width mismatch or a slow terminal can no longer wrap
                // rows and shift/distort popups or the rest of the frame. The
                // hardware cursor is always parked on the IME anchor (even
                // when hidden for the blink-off phase), never left at the
                // bottom-right cell after painting a frame.
                let accent = screen.theme.accent.clone();
                let mut out = std::io::stdout().lock();
                let frame_changed = frame != last_frame;
                if frame_changed {
                    let _ = out.write_all(b"\x1b[?2026h\x1b[?25l\x1b[H");
                    let _ = out.write_all(frame.as_bytes());
                }
                if let Some((cx, cy)) = cursor.or(anchor) {
                    let _ = write!(out, "\x1b[{};{}H\x1b]12;{}\x07", cy + 1, cx + 1, accent);
                }
                if cursor.is_some() {
                    let _ = out.write_all(b"\x1b[?25h");
                } else {
                    let _ = out.write_all(b"\x1b[?25l");
                }
                if frame_changed { let _ = out.write_all(b"\x1b[?2026l"); }
                let _ = out.flush();
                last_frame = frame;
                last_cursor = cursor;
                last_anchor = anchor;
            }
            app.force_redraw = app.running || app.streaming.is_some();
        }
    }
    drop(_guard);
    host.shutdown().await;
    Ok(app.exit_code)
}
fn map_key(ke: KeyEvent) -> Option<TuiKey> {
    let ctrl = ke.modifiers.contains(KeyModifiers::CONTROL);
    let shift = ke.modifiers.contains(KeyModifiers::SHIFT);
    let alt = ke.modifiers.contains(KeyModifiers::ALT);
    let named = |n: &str| Some(TuiKey { name: n.into(), text: None, ctrl, shift, alt });
    match ke.code {
        KeyCode::Enter => named("enter"),
        KeyCode::Esc => named("escape"),
        KeyCode::Backspace => named("backspace"),
        KeyCode::Delete => named("delete"),
        KeyCode::Up => named("up"),
        KeyCode::Down => named("down"),
        KeyCode::Left => named("left"),
        KeyCode::Right => named("right"),
        KeyCode::Home => named("home"),
        KeyCode::End => named("end"),
        KeyCode::PageUp => named("pgup"),
        KeyCode::PageDown => named("pgdn"),
        KeyCode::Tab => Some(TuiKey { name: "tab".into(), text: None, ctrl, shift: false, alt }),
        KeyCode::BackTab => Some(TuiKey { name: "tab".into(), text: None, ctrl, shift: true, alt }),
        KeyCode::Char(c) => {
            if ctrl { Some(TuiKey { name: c.to_lowercase().to_string(), text: Some(c.to_string()), ctrl: true, shift, alt }) }
            else { Some(TuiKey { name: "char".into(), text: Some(c.to_string()), ctrl: false, shift, alt }) }
        }
        _ => None,
    }
}

// helper to avoid unused warnings / public accessors
impl Host {
    pub fn events_public(&self) -> Vec<Value> { self.events() }
}
