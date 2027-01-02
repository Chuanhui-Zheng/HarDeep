use hardeep::runtime::validate_workflow;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")) }
fn read(rel: &str) -> String { fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}")) }
fn exists(rel: &str) -> bool { root().join(rel).exists() }
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.exists() { return; }
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(name.as_str(), ".git" | "target" | "node_modules" | ".hardeep") { continue; }
        let p = entry.path();
        if p.is_dir() { walk(&p, out); } else { out.push(p); }
    }
}
fn tracked_text_files() -> Vec<PathBuf> {
    let mut all = Vec::new();
    for rel in [".", "src", "tests", "docs", "site", "npm", "workflows", ".github", "examples"] {
        let p = root().join(rel);
        if p.is_file() { all.push(p); } else { walk(&p, &mut all); }
    }
    all.sort(); all.dedup();
    all.into_iter().filter(|p| {
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        matches!(ext.as_str(), "md" | "html" | "js" | "mjs" | "json" | "css" | "sh" | "rs" | "swift" | "toml" | "yml" | "yaml" | "txt" | "lock") || p.file_name().and_then(|s| s.to_str()) == Some("LICENSE") || p.file_name().and_then(|s| s.to_str()) == Some("NOTICE")
    }).collect()
}

#[test]
fn pure_rust_invariant_allowed_js_and_removed_artifacts() {
    // Core implementation, CLI, tests and examples are Rust. Only packaging + static site may be JS.
    let allowed_js: BTreeSet<&str> = ["npm/cli.js", "npm/install.js", "site/app.js"].into_iter().collect();
    let mut seen_js = BTreeSet::new();
    let mut files = Vec::new(); walk(&root(), &mut files);
    for f in files {
        let rel = f.strip_prefix(root()).unwrap().to_string_lossy().replace('\\', "/");
        if rel.ends_with(".js") || rel.ends_with(".mjs") || rel.ends_with(".cjs") {
            assert!(allowed_js.contains(rel.as_str()), "unexpected JavaScript file outside thin npm installer/site: {rel}");
            seen_js.insert(rel.clone());
        }
    }
    assert_eq!(seen_js.iter().map(String::as_str).collect::<BTreeSet<_>>(), allowed_js);
    for rust_dir in ["src", "tests", "examples"] {
        let mut list = Vec::new(); walk(&root().join(rust_dir), &mut list);
        assert!(list.iter().all(|p| {
            let ext = p.extension().and_then(|s| s.to_str());
            ext == Some("rs") || ext == Some("swift") || p.components().any(|c| c.as_os_str() == "fixtures")
        }), "{rust_dir} contains non-Rust implementation files");
    }
    assert!(exists("Cargo.toml") && exists("Cargo.lock") && exists("src/lib.rs") && exists("src/main.rs"));
    let cargo = read("Cargo.toml");
    assert!(cargo.contains("name = \"hardeep\"") && cargo.contains("version = \"0.7.6\""));
    for removed in ["benchmarks", "test/mock-server.js", "scripts/pty-smoke.py", "bin/hardeep.js", "src/cli.js", "scripts/check.js", "scripts/render-demo.js"] {
        assert!(!exists(removed), "removed artifact still present: {removed}");
    }
    // No mentions of another harness anywhere in tracked text.
    let other = ["ri", "sso"].concat();
    let mut offenders = Vec::new();
    for f in tracked_text_files() {
        let rel = f.strip_prefix(root()).unwrap().to_string_lossy().to_string();
        if rel == "tests/docs_site.rs" { continue; }
        if let Ok(text) = fs::read_to_string(&f) { if text.to_lowercase().contains(&other) { offenders.push(rel); } }
    }
    assert!(offenders.is_empty(), "files mentioning another harness: {offenders:?}");
    for rel in ["README.md", "site/index.html", "site/docs.html", "site/changelog.html"] {
        let text = read(rel);
        let lower = text.to_lowercase();
        for bad in ["bench-tab", "effective units", "benchmarks/report.json", "mock deepseek"] { assert!(!lower.contains(bad), "{rel} must not present simulated benchmark data"); }
    }
}

#[test]
fn readme_documents_rust_tui_install_providers_and_centered_links() {
    let readme = read("README.md");
    assert!(readme.contains("docs/demo.gif") && exists("docs/demo.gif"));
    let gif = fs::metadata(root().join("docs/demo.gif")).unwrap().len();
    assert!(gif > 500_000 && gif < 9_500_000, "demo gif size {gif}");
    assert_eq!(fs::metadata(root().join("site/assets/demo.gif")).unwrap().len(), gif);
    assert_eq!(fs::read(root().join("docs/demo.gif")).unwrap(), fs::read(root().join("site/assets/demo.gif")).unwrap());
    assert!(readme.contains("npm install -g github:Chuanhui-Zheng/HarDeep"));
    assert!(readme.contains("cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.7.6 --locked"));
    assert!(readme.contains("MIT") && readme.contains("not affiliated with or endorsed by DeepSeek AI"));
    for token in ["deepseek", "openai-compatible", "anthropic-compatible", "gemini", "auto", "read_image", "ocr_document", "mcp__<server>__<tool>", "DeepSeek Harness", "No provider or model is created by default", "No simulated benchmark numbers", "docs/icon.png", "release-v0.7.6", "Launch screen", "+ New session", "ctx [████▒▒▒▒] 50.0%", "Shift+Tab", "hardeep-0.7.6.tgz", "pure-Rust", "tk/s", "left-aligned", "context bar", "update", "Website", "Docs", "Changelog", "Releases"] {
        assert!(readme.contains(token), "README missing {token}");
    }
    assert!(!readme.contains("v1.0.0"), "README should target v0.7.6");
    assert!(readme.contains("<p align=\"center\">") && readme.contains("https://chuanhui-zheng.github.io/HarDeep/"));
    // README must not claim the runtime is Node.
    assert!(!readme.contains("Requires Node.js") && !readme.contains("Node >= 22.13"));
    let pkg: Value = serde_json::from_str(&read("package.json")).unwrap();
    assert_eq!(pkg["version"], "0.7.6");
    assert!(pkg.get("dependencies").is_none(), "npm package must have zero runtime dependencies");
    assert_eq!(pkg["bin"]["hardeep"], "npm/cli.js");
    assert!(!pkg["files"].as_array().unwrap().iter().any(|v| v == "src/cli.js"));
    // npm's git-dependency preparation inherits `global` and can leave a dangling
    // temp-clone symlink; keep lifecycle/prepare hooks out of package.json and
    // prepare the native binary lazily from the launcher instead.
    for trigger in ["postinstall", "preinstall", "install", "prepare", "prepack", "build"] {
        assert!(pkg["scripts"].get(trigger).is_none(), "package.json scripts.{trigger} re-introduces the npm git-prepare bug");
    }
    let cli = read("npm/cli.js");
    assert!(cli.contains("install.js") && cli.contains("findBinary"), "launcher must lazily install the binary");
}

#[test]
fn website_old_navy_aqua_palette_full_viewport_and_install_highlight() {
    let index = read("site/index.html"); let docs = read("site/docs.html"); let changelog = read("site/changelog.html");
    let app = read("site/app.js"); let css = read("site/styles.css"); let install_sh = read("site/install.sh");
    for (name, html) in [("index", &index), ("docs", &docs), ("changelog", &changelog)] {
        assert!(html.contains("assets/icon.png"), "{name} references icon");
        assert!(html.contains("styles.css") && html.contains("app.js") && html.contains("MIT"));
        assert!(html.contains("class=\"nav-github\"") && html.contains("https://github.com/Chuanhui-Zheng/HarDeep"));
        assert!(!html.contains("http://fonts.") && !html.contains("https://fonts.") && !html.contains("cdn.") && !html.contains("unpkg") && !html.contains("jsdelivr"));
        assert!(!html.contains("v1.0.0"), "{name} should not mention v1.0.0");
        assert!(html.contains("#06111f"), "{name} theme color should be old navy");
        assert!(!html.contains("#080a10") && !html.contains("#ff8c42"), "{name} should not use black/orange tokens");
        assert!(!html.contains("0.9.2"), "{name} must not mention stale version 0.9.2");
        // Persistent header Install is a primary Quickstart-style button next to GitHub.
        let nav = html.find("<nav class=\"nav-links\" id=\"navLinks\"").unwrap_or_else(|| panic!("{name} has primary nav"));
        let tail = &html[nav..];
        let install_pos = tail.find("class=\"btn btn-primary nav-install\"").unwrap_or_else(|| panic!("{name} nav install button"));
        let github_pos = tail.find("class=\"nav-github\"").unwrap();
        assert!(install_pos < github_pos, "{name}: nav Install button sits next to GitHub");
        assert!(tail[install_pos..github_pos].contains("#install") || tail[install_pos..github_pos].contains("index.html#install"));
    }
    // The landing deck keeps exactly four slides: Home, The bill, Compare/Reviews, Install.
    let slides = index.matches("class=\"slide").count();
    assert_eq!(slides, 4, "slides count {slides}");
    assert!(index.contains("class=\"deck\"") && index.contains("id=\"deckRail\""));
    for id in ["id=\"hero\"", "id=\"problem\"", "id=\"reviews\"", "id=\"install\""] { assert!(index.contains(id), "index missing slide {id}"); }
    for id in ["id=\"context\"", "id=\"tools\"", "id=\"providers\"", "id=\"tui\""] { assert!(!index.contains(id), "index should drop slide {id}"); }
    assert!(index.contains("The bill is not one big prompt.") && index.contains("No synthetic scoreboard."));
    assert!(index.contains("pure Rust") && index.contains("zero npm runtime") && index.contains("tk/s"));
    // The current demo GIF is the real v0.7.5 TUI recording (tool cards, groups, thinking review), reused for v0.7.6 because that release has no TUI visual change.
    assert_eq!(fs::read(root().join("docs/demo.gif")).unwrap(), fs::read(root().join("docs/releases/tui-v0.7.5.gif")).unwrap());
    assert_eq!(fs::read(root().join("site/assets/demo.gif")).unwrap(), fs::read(root().join("site/assets/releases/tui-v0.7.5.gif")).unwrap());
    // old palette tokens preserved
    for token in ["--ink: #06111f", "--aqua: #5de4d0", "--aqua-2: #2bb8c4", "--amber: #ffb454", "--gold: #ffd27a", "--text: #dcebf4"] {
        assert!(css.contains(token), "CSS missing old palette token {token}");
    }
    assert!(!css.contains("#080a10") && !css.contains("#ff8c42") && !css.contains("#ffb37a") && !css.contains("#ffd0a3") && !css.contains("255, 140, 66") && !css.contains("255, 179, 122"), "website must not keep black/orange palette");
    // full viewport + fixed header + larger UI/highlighted install
    assert!(css.contains("scroll-snap-type: y mandatory"));
    assert!(css.contains("scroll-snap-align: start"));
    assert!(css.contains("height: 100vh; min-height: 100vh"));
    assert!(css.contains(".deck-mode .site-header { position: fixed;"));
    assert!(css.contains("font-size: clamp(14.2px, 1.85vh, 18px)"));
    assert!(css.contains(".deck .install-card") && css.contains("box-shadow: 0 0 0 1px rgba(93, 228, 208, 0.18) inset, 0 0 44px rgba(93, 228, 208, 0.24)"));
    assert!(css.contains(".deck .install-code pre { font-size: 1.08rem"));
    assert!(css.contains(".deck .review-card") && css.contains("min-height: 25rem"));
    assert!(app.contains("deck-mode") && app.contains("ArrowDown") && app.contains("scrollTo"));
    assert!(!app.to_lowercase().contains("bench") && !app.to_lowercase().contains(&["ris", "so"].concat()));
    assert!(app.contains("cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.7.6 --locked"));
    assert!(app.contains("npm install -g ./hardeep-0.7.6.tgz"));
    assert!(css.contains(".nav-links a.nav-install") && css.contains("linear-gradient(135deg, var(--aqua), #8ff0e2)"));
    assert!(!app.contains("Node.js ≥ 22.13") && !app.contains("node bin/hardeep.js"));
    assert!(install_sh.contains("HARDEEP_VERSION") && install_sh.contains("cargo install") && install_sh.contains("pure Rust"));
    let sh_check = Command::new("sh").args(["-n", root().join("site/install.sh").to_str().unwrap()]).output().unwrap();
    assert!(sh_check.status.success(), "site/install.sh syntax: {}", String::from_utf8_lossy(&sh_check.stderr));
    assert!(docs.contains("id=\"quickstart\"") && docs.contains("id=\"providers\"") && docs.contains("id=\"context\"") && docs.contains("id=\"tools\"") && docs.contains("id=\"multimodal\"") && docs.contains("id=\"extensions\""));
    assert!(docs.contains("No simulated benchmark numbers") && docs.contains("Launch screen") && docs.contains("Shift+Tab") && docs.contains("ctx [████▒▒▒▒] 50.0%") && docs.contains("pure-Rust"));
    assert!(changelog.contains("2026-09-12") && changelog.contains("2026-10-02") && changelog.contains("v0.1.0") && changelog.contains("v0.7.6") && changelog.contains("v0.7.5") && changelog.contains("v0.2.0"));
    assert!(index.contains("0.7.6") && docs.contains("0.7.6") && changelog.contains("0.7.5"));
}

#[test]
fn website_matches_repo_version_commands_and_release_history() {
    let cargo = read("Cargo.toml");
    let version = cargo.lines().find_map(|l| l.strip_prefix("version = \"")).and_then(|r| r.strip_suffix('"')).expect("Cargo version");
    assert_eq!(version, "0.7.6");
    let pkg: Value = serde_json::from_str(&read("package.json")).unwrap();
    assert_eq!(pkg["version"], version, "package.json must match Cargo version");
    let checks: [(&str, Vec<String>); 7] = [
        ("README.md", vec![format!("release-v{version}"), format!("--tag v{version}"), format!("hardeep-{version}.tgz"), "© 2026–2027".into()]),
        ("LICENSE", vec!["Copyright (c) 2026–2027".into()]),
        ("site/index.html", vec![format!("v{version}"), format!("HarDeep {version}"), "left-aligned".into(), "assistant header".into(), "© 2026–2027".into()]),
        ("site/docs.html", vec![format!("HarDeep v{version}"), format!("--tag v{version}"), format!("hardeep-{version}.tgz"), "© 2026–2027".into()]),
        ("site/changelog.html", vec![format!("v{version}"), format!("CURRENT RELEASE · v{version}"), "© 2026–2027".into()]),
        ("site/app.js", vec![format!("--tag v{version}"), format!("hardeep-{version}.tgz"), format!("releases/tag/v{version}")]),
        ("site/install.sh", vec![format!("HARDEEP_VERSION:-{version}")]),
    ];
    for (rel, needles) in checks {
        let text = read(rel);
        for needle in &needles {
            assert!(text.contains(needle), "{rel} is out of sync with repo version {version}: missing {needle}");
        }
    }
    // The website must mirror the exact release timeline from CHANGELOG.md.
    let repo_versions: Vec<String> = read("CHANGELOG.md").lines().filter_map(|l| {
        l.strip_prefix("## v").and_then(|r| r.split_whitespace().next()).map(|v| format!("v{v}"))
    }).collect();
    let site_versions: Vec<String> = read("site/changelog.html").lines().filter_map(|l| {
        let i = l.find("class=\"tl-date\"><b>")?;
        let rest = &l[i..];
        let end = rest.find("</b>")?;
        let tail = &rest[end + 4..];
        let close = tail.find("</div>")?;
        Some(tail[..close].trim().to_string())
    }).collect();
    assert_eq!(site_versions, repo_versions, "site/changelog.html must list the same releases as CHANGELOG.md");
    assert_eq!(repo_versions.len(), 23);
    assert_eq!(repo_versions.first().map(String::as_str), Some("v0.7.6"));
    assert!(repo_versions.contains(&"v0.7.5".to_string()));
    // site/docs.html slash commands must cover every canonical TUI command.
    let docs = read("site/docs.html");
    for cmd in ["help", "model", "provider", "mode", "plan", "yolo", "goal", "context", "thinking", "compact",
        "memory", "remember", "tasks", "agents", "workflows", "sessions", "tree", "new", "fork", "rename",
        "archive", "delete", "rewind", "copy", "export", "theme", "image", "prompt", "mcp", "ext", "status",
        "trust", "update", "quit"] {
        assert!(docs.contains(&format!("<code>/{cmd}</code>")), "site/docs.html missing slash command /{cmd}");
    }
    // Current TUI docs and site copy must not advertise stale click hints or the old right-aligned token box.
    for rel in ["README.md", "docs/TUI.md", "CHANGELOG.md", "site/index.html", "site/docs.html", "site/changelog.html"] {
        let text = read(rel);
        for stale in ["click to expand", "click to collapse", "click-to-expand", "appears on the right", "input/output/tk·s box"] {
            assert!(!text.contains(stale), "{rel} still contains stale UI copy: {stale}");
        }
    }
}

#[test]
fn icon_is_transparent_and_docs_reviews_are_current() {
    let svg = read("docs/icon.svg");
    assert!(svg.contains("viewBox=\"0 0 128 128\""));
    assert!(!svg.to_lowercase().contains("<rect"), "no background tile rect");
    assert!(!svg.to_lowercase().contains("white") && !svg.contains("#fff"));
    assert!(svg.contains("Transparent background"));
    assert_eq!(read("site/assets/icon.svg"), svg);
    for rel in ["docs/icon.png", "site/assets/icon.png", "site/assets/favicon.png"] {
        let bytes = fs::read(root().join(rel)).unwrap();
        assert_eq!(bytes[0], 0x89); assert_eq!(bytes[25], 6, "{rel} must be RGBA");
    }
    for (rel, needles) in [
        ("docs/TUI.md", vec!["Launch screen", "no sidebar", "Session bar", "ctx [████▒▒▒▒] 50.0%", "#05080d", "#3ce6c4", "#5aa9ff", "Shift+Tab", "tk/s", "mouse wheel", "Update", "Ran N shell commands", "Ctrl+Y"]),
        ("docs/CONTEXT-ENGINE.md", vec!["compactAt", "0.68", "ctx [████▒▒▒▒] 50.0%", "src/context.rs"]),
        ("docs/HARNESS-CONTRACT.md", vec!["mcp__<server>__<tool>", "registerTool" ]),
        ("docs/ARCHITECTURE.md", vec!["No implicit provider", "Anthropic", "Gemini", "pure-Rust"]),
        ("CHANGELOG.md", vec!["v0.1.0", "v0.7.5", "v0.7.6", "23 milestones", "2026-12-26", "Rust"]),
        ("docs/BENCHMARKS.md", vec!["No synthetic benchmark numbers", "DeepSeek Harness"]),
    ] {
        let text = read(rel);
        for n in needles { assert!(text.contains(n), "{rel} missing {n}"); }
        assert!(!text.contains("v1.0.0"));
    }
    assert!(!read("CHANGELOG.md").contains("v1.0.0"));
    let index = read("docs/KERNEL-REVIEWS.md");
    for (i, file) in ["01-core.md", "02-provider.md", "03-context.md", "04-tools.md", "05-runtime.md", "06-tui.md"].iter().enumerate() {
        let rel = format!("docs/kernel-reviews/{file}");
        let text = read(&rel);
        assert!(text.contains(&format!("Review 0{}", i + 1)) && text.contains("**Date:** 2026-") && text.contains("DeepSeek Harness"), "{rel} date/reference");
        assert!(index.contains(&format!("kernel-reviews/{file}")), "index links {file}");
    }
    for rel in ["workflows/plan.json", "workflows/review.json"] {
        let v: Value = serde_json::from_str(&read(rel)).unwrap();
        validate_workflow(&v, rel).unwrap();
    }
    assert!(!root().join("benchmarks/report.json").exists());
}
