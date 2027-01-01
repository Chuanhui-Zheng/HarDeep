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
    assert!(cargo.contains("name = \"hardeep\"") && cargo.contains("version = \"0.7.3\""));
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
    for rel in ["README.md", "site/index.html", "site/install.html", "site/bill.html", "site/compare.html"] {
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
    assert!(readme.contains("cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.7.3 --locked"));
    assert!(readme.contains("MIT") && readme.contains("not affiliated with or endorsed by DeepSeek AI"));
    for token in ["deepseek", "openai-compatible", "anthropic-compatible", "gemini", "auto", "read_image", "ocr_document", "mcp__<server>__<tool>", "DeepSeek Harness", "No provider or model is created by default", "No simulated benchmark numbers", "docs/icon.png", "release-v0.7.3", "Launch screen", "+ New session", "ctx [████▒▒▒▒] 50.0%", "Shift+Tab", "hardeep-0.7.3.tgz", "pure-Rust", "tk/s", "left-aligned", "context bar", "update", "Website", "Docs", "Changelog", "Releases"] {
        assert!(readme.contains(token), "README missing {token}");
    }
    assert!(!readme.contains("v1.0.0"), "README should target v0.7.3");
    assert!(readme.contains("<p align=\"center\">") && readme.contains("https://chuanhui-zheng.github.io/HarDeep/"));
    // README must not claim the runtime is Node.
    assert!(!readme.contains("Requires Node.js") && !readme.contains("Node >= 22.13"));
    let pkg: Value = serde_json::from_str(&read("package.json")).unwrap();
    assert_eq!(pkg["version"], "0.7.3");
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
fn website_four_pages_match_repo_and_nav_install_is_primary_button() {
    let pages = ["site/index.html", "site/install.html", "site/bill.html", "site/compare.html"];
    assert!(!exists("site/docs.html") && !exists("site/changelog.html"), "site ships exactly four content pages");
    let app = read("site/app.js"); let css = read("site/styles.css"); let install_sh = read("site/install.sh");
    let cargo = read("Cargo.toml"); let pkg = read("package.json"); let readme = read("README.md");
    assert!(cargo.contains("version = \"0.7.3\"") && pkg.contains("\"version\": \"0.7.3\"") && readme.contains("v0.7.3"));
    for rel in pages {
        let html = read(rel);
        assert!(html.contains("assets/icon.png"), "{rel} references icon");
        assert!(html.contains("styles.css") && html.contains("app.js") && html.contains("MIT"));
        assert!(html.contains("class=\"nav-github\"") && html.contains("https://github.com/Chuanhui-Zheng/HarDeep"));
        assert!(html.contains("0.7.3"), "{rel} must display the current release v0.7.3");
        assert!(!html.contains("0.9.2"), "{rel} must not mention stale version 0.9.2");
        assert!(!html.contains("v1.0.0"), "{rel} should not mention v1.0.0");
        assert!(!html.contains("docs.html") && !html.contains("changelog.html"), "{rel} must not link to removed pages");
        assert!(!html.contains("http://fonts.") && !html.contains("https://fonts.") && !html.contains("cdn.") && !html.contains("unpkg") && !html.contains("jsdelivr"));
        assert!(html.contains("#06111f"), "{rel} theme color should be old navy");
        assert!(!html.contains("#080a10") && !html.contains("#ff8c42"), "{rel} should not use black/orange tokens");
        // The persistent header carries an Install button styled like the Quickstart primary button, next to GitHub.
        let nav = html.find("<nav class=\"nav-links\"").unwrap_or_else(|| panic!("{rel} has primary nav"));
        let tail = &html[nav..];
        let install_pos = tail.find("class=\"btn btn-primary nav-install\"").unwrap_or_else(|| panic!("{rel} nav install button"));
        let github_pos = tail.find("class=\"nav-github\"").unwrap();
        assert!(install_pos < github_pos, "{rel}: nav Install button sits next to GitHub");
        assert!(tail[install_pos..github_pos].contains("href=\"install.html\""), "{rel}: nav Install points to install.html");
    }
    // Palette tokens and nav Install styling match the primary Quickstart button.
    for token in ["--ink: #06111f", "--aqua: #5de4d0", "--aqua-2: #2bb8c4", "--amber: #ffb454", "--gold: #ffd27a", "--text: #dcebf4"] {
        assert!(css.contains(token), "CSS missing old palette token {token}");
    }
    assert!(!css.contains("#080a10") && !css.contains("#ff8c42") && !css.contains("#ffb37a") && !css.contains("#ffd0a3") && !css.contains("255, 140, 66") && !css.contains("255, 179, 122"), "website must not keep black/orange palette");
    assert!(css.contains(".nav-links a.nav-install") && css.contains("linear-gradient(135deg, var(--aqua), #8ff0e2)"), "nav Install shares the primary button gradient");
    assert!(css.contains(".btn-primary") && css.contains("linear-gradient(135deg, var(--aqua), #8ff0e2)"));
    // app.js keeps copy/mobile/install-tab behaviour and the exact v0.7.3 install commands.
    assert!(!app.to_lowercase().contains("bench") && !app.to_lowercase().contains(&["ris", "so"].concat()));
    assert!(!app.contains("deck-mode"));
    assert!(app.contains("npm install -g github:Chuanhui-Zheng/HarDeep"));
    assert!(app.contains("cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.7.3 --locked"));
    assert!(app.contains("curl -fsSL https://chuanhui-zheng.github.io/HarDeep/install.sh | sh"));
    assert!(app.contains("npm install -g ./hardeep-0.7.3.tgz"));
    assert!(!app.contains("Node.js ≥ 22.13") && !app.contains("node bin/hardeep.js"));
    assert!(install_sh.contains("HARDEEP_VERSION") && install_sh.contains("cargo install") && install_sh.contains("pure Rust"));
    let sh_check = Command::new("sh").args(["-n", root().join("site/install.sh").to_str().unwrap()]).output().unwrap();
    assert!(sh_check.status.success(), "site/install.sh syntax: {}", String::from_utf8_lossy(&sh_check.stderr));
    // Page 1: home
    let index = read("site/index.html");
    assert!(index.contains("long-context tax") && index.contains("Context Tide") && index.contains("assets/demo.gif"));
    assert!(index.matches("class=\"review-card\"").count() >= 3, "home links to the three other pages");
    for href in ["href=\"bill.html\"", "href=\"install.html\"", "href=\"compare.html\""] { assert!(index.contains(href), "home links {href}"); }
    // Page 2: install
    let install = read("site/install.html");
    assert!(install.contains("id=\"quickstart\""));
    for token in [
        "npm install -g github:Chuanhui-Zheng/HarDeep",
        "cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.7.3 --locked",
        "curl -fsSL https://chuanhui-zheng.github.io/HarDeep/install.sh | sh",
        "npm install -g ./hardeep-0.7.3.tgz",
        "Rust 1.85", "~/.hardeep/auth.json", "no provider and no model", "hardeep doctor --online",
        "hardeep blueprint --json", "--tool-pack core", "19 built-in tools",
    ] { assert!(install.contains(token), "install page missing {token}"); }
    // Page 3: the bill
    let bill = read("site/bill.html");
    assert!(bill.contains("The bill is not one big prompt.<br>It is every prompt."));
    for token in ["0.68", "0.76", "0.86", "0.32", "35%", "2,600", "160", "reasoning_content", "prefix: true", "deepseek_web_search", "deepseek_read_url", "0.5×–2.0×", "docs/DEEPSEEK.md", "docs/CONTEXT-ENGINE.md"] {
        assert!(bill.contains(token), "bill page missing {token}");
    }
    // Page 4: compare & evaluation — must match docs/BENCHMARKS.md and docs/KERNEL-REVIEWS.md
    let compare = read("site/compare.html");
    for token in ["DeepSeek Harness", "No synthetic scoreboard", "No simulated benchmark numbers", "No invented numbers",
        "2026-09-19", "2026-09-21", "2026-09-30", "2026-10-12", "2026-11-23", "2026-11-26",
        "01-core.md", "02-provider.md", "03-context.md", "04-tools.md", "05-runtime.md", "06-tui.md",
        "cargo test --locked", "tests/deepseek.rs", "hardeep doctor --online", "HARDEEP_LIVE_TEST=1",
        "deepseek-v4.1-flash", "docs/BENCHMARKS.md", "docs/KERNEL-REVIEWS.md", "still pending", "v0.7.3"]
    { assert!(compare.contains(token), "compare page missing {token}"); }
    assert!(!compare.contains("0.9.2"));
    // sitemap mirrors the four pages
    let sitemap = read("site/sitemap.xml");
    assert_eq!(sitemap.matches("<url>").count(), 4);
    for loc in ["https://chuanhui-zheng.github.io/HarDeep/", "https://chuanhui-zheng.github.io/HarDeep/install.html", "https://chuanhui-zheng.github.io/HarDeep/bill.html", "https://chuanhui-zheng.github.io/HarDeep/compare.html"] {
        assert!(sitemap.contains(loc), "sitemap missing {loc}");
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
        ("docs/TUI.md", vec!["Launch screen", "no sidebar", "Session bar", "ctx [████▒▒▒▒] 50.0%", "#05080d", "#3ce6c4", "#5aa9ff", "Shift+Tab", "tk/s", "mouse wheel", "Update"]),
        ("docs/CONTEXT-ENGINE.md", vec!["compactAt", "0.68", "ctx [████▒▒▒▒] 50.0%", "src/context.rs"]),
        ("docs/HARNESS-CONTRACT.md", vec!["mcp__<server>__<tool>", "registerTool" ]),
        ("docs/ARCHITECTURE.md", vec!["No implicit provider", "Anthropic", "Gemini", "pure-Rust"]),
        ("CHANGELOG.md", vec!["v0.1.0", "v0.7.3", "20 milestones", "2026-12-26", "Rust"]),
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
