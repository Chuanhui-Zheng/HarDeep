use crate::core::*;
use crate::context::*;
use crate::host::*;
use crate::provider::*;
use crate::runtime::*;
use crate::tools::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex as AsyncMutex;
use std::sync::Arc;

pub fn general_help() -> String {
    format!("HarDeep {VERSION} — a DeepSeek-native terminal coding agent with a tide-staged context economy

Usage:
  hardeep [options]                         Start the interactive TUI
  hardeep exec [options] \"<prompt>\" | -     Headless run (text or --jsonl events)
  hardeep doctor [--online] [--json]        Check key, endpoint, trust, sandbox and storage
  hardeep blueprint [--json]                Print the routed model, context budget, tools and policy
  hardeep compact [--session id] [--json]   Force fold the current session history
  hardeep context [--session id] [--json]   Show the current context ledger without folding
  hardeep rewind [--at n] [--dry-run]       Preview or restore files + conversation to before a user turn
  hardeep sessions [list|show|rename|archive|delete|fork]
  hardeep workflow [list|show|run <name> \"<task>\"]
  hardeep goal [status|set \"<objective>\"|pause|resume|done|clear]
  hardeep memory [list|add \"<text>\"|remove <id>] [--scope user|project]
  hardeep config [path|list|get <key>|set <key> <value>]
  hardeep mcp [list|tools|resources|read <uri>|call <server> <tool> <json>|add|remove]
  hardeep extension [list|install <npm/git/path>|remove <name>|prompt [list|show|render]]
  hardeep prompt [list|render <name> [args]]  Render a prompt template
  hardeep trust | untrust                    Persist workspace trust for this folder
  hardeep update [--check]                  Check for a newer release and optionally update
  hardeep version

TUI options:
  --resume [session-id]    Resume the latest or a specific session
  --fork <session-id>      Fork a saved session and resume the copy
  -C, --cwd <dir>          Workspace directory (default: current directory)
  --theme <name>           abyss | dawn | kelp | mono
  --plan | --yolo          Start in read-only plan mode / Full access
  --model <id> --provider <id> --base-url <url> --kind <auto|openai-compatible|anthropic-compatible|deepseek|gemini> --effort <off|low|high|max>
  --trust | --untrusted    Override workspace trust for this invocation
  --tool-pack core|all     Tool manifest (default: core)

Examples:
  hardeep
  hardeep exec --verifier \"npm test\" \"Fix the failing test\"
  hardeep exec --jsonl --goal \"Ship the parser fix\" \"Start working\"
  printf '%s' \"$PROMPT\" | hardeep exec -
  hardeep doctor --online

