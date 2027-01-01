#!/usr/bin/env node
'use strict';
/*
 * HarDeep npm installer — dependency-free styled installer UI for the native Rust binary.
 * All HarDeep functionality lives in the Rust crate; this file only places the binary on PATH.
 */
const fs = require('node:fs');
const path = require('node:path');
const https = require('node:https');
const http = require('node:http');
const { spawn } = require('node:child_process');

const pkg = JSON.parse(fs.readFileSync(path.join(__dirname, '..', 'package.json'), 'utf8'));
const VERSION = pkg.version;
const ROOT = path.resolve(__dirname, '..');
const BIN_NAME = process.platform === 'win32' ? 'hardeep.exe' : 'hardeep';
const BIN_DIR = path.join(__dirname, 'bin');
const TARGET_BIN = path.join(BIN_DIR, BIN_NAME);

// npm often hides lifecycle stdout. On a real interactive terminal write the UI
// directly to the controlling TTY so the styled installer is still visible.
let UI_FD = null;
for (const candidate of process.platform === 'win32' ? ['CONOUT$'] : ['/dev/tty']) {
  try { UI_FD = fs.openSync(candidate, 'w'); break; } catch { UI_FD = null; }
}
function writeOut(text) {
  if (UI_FD !== null) { try { fs.writeSync(UI_FD, text); return; } catch { UI_FD = null; } }
  process.stdout.write(text);
}
function line(text = '') { writeOut(text + '\n'); }
const COLOR = (UI_FD !== null || process.stdout.isTTY) && !process.env.NO_COLOR && process.env.TERM !== 'dumb' || process.env.HARDEEP_INSTALL_COLOR === '1';
const C = (code, text) => (COLOR ? `\x1b[${code}m${text}\x1b[0m` : text);
const teal = (t) => C('38;2;60;230;196', t);
const blue = (t) => C('38;2;90;169;255', t);
const dim = (t) => C('2', t);
const bold = (t) => C('1', t);
const green = (t) => C('38;2;94;240;176', t);
const red = (t) => C('38;2;255;107;122', t);
const gray = (t) => C('38;2;138;166;189', t);

function platformTriple() {
  const osName = process.platform === 'darwin' ? 'apple-darwin'
    : process.platform === 'linux' ? 'unknown-linux-gnu'
    : process.platform === 'win32' ? 'pc-windows-msvc' : null;
  const arch = process.arch === 'arm64' ? 'aarch64'
    : process.arch === 'x64' ? 'x86_64'
    : process.arch === 'ia32' ? 'i686' : null;
  return osName && arch ? `${arch}-${osName}` : null;
}
const triple = platformTriple();

function banner() {
  const art = [
    '  ██╗  ██╗ █████╗ ██████╗    ██████╗ ███████╗███████╗██████╗ ',
    '  ██║  ██║██╔══██╗██╔══██╗   ██╔══██╗██╔════╝██╔════╝██╔══██╗',
    '  ███████║███████║██████╔╝   ██║  ██║█████╗  █████╗  ██████╔╝',
    '  ██╔══██║██╔══██║██╔══██╗   ██║  ██║██╔══╝  ██╔══╝  ██╔═══╝ ',
    '  ██║  ██║██║  ██║██║  ██║   ██████╔╝███████╗███████╗██║     ',
    '  ╚═╝  ╚═╝╚═╝  ╚═╝╚═╝  ╚═╝   ╚═════╝ ╚══════╝╚══════╝╚═╝     ',
  ];
  const paint = (text, i) => i < 2 ? teal(text) : (i < 4 ? blue(text) : gray(text));
  line('');
  art.forEach((row, i) => line(' ' + paint(row, i)));
  line('');
  line(`  ${teal('◉')} ${bold('pure-Rust DeepSeek terminal harness')} ${dim('· v' + VERSION)}`);
  line(`  ${dim('──────────────────────────────────────────────────────────────')}`);
  line(`  ${teal('◆')} platform  ${gray(triple || `${process.platform}-${process.arch}`)}`);
  line(`  ${teal('◆')} target    ${gray(path.join('npm', 'bin', BIN_NAME))}`);
  line('');
}
function step(icon, color, label, detail = '') {
  line(`  ${color(icon)} ${bold(label)}${detail ? `  ${gray(detail)}` : ''}`);
}
function fail(message) {
  line('');
  step('✗', red, 'Install failed', message);
  line('');
  process.exit(1);
}
function isExecutable(file) {
  try { const s = fs.statSync(file); return s.isFile() && s.size > 10000; } catch { return false; }
}
function newestSourceMtime(root) {
  let newest = 0;
  const visit = (p) => {
    let st;
    try { st = fs.statSync(p); } catch { return; }
    if (st.isDirectory()) {
      let entries = [];
      try { entries = fs.readdirSync(p); } catch { return; }
      for (const entry of entries) visit(path.join(p, entry));
    } else if (st.isFile()) {
      newest = Math.max(newest, st.mtimeMs);
    }
  };
  for (const rel of ['Cargo.toml', 'Cargo.lock', 'src']) visit(path.join(root, rel));
  return newest;
}
function staleSourceBuild(file, root) {
  try {
    if (!fs.statSync(file).isFile()) return false;
    return newestSourceMtime(root) > fs.statSync(file).mtimeMs + 1000;
  } catch { return false; }
}

function copyBinary(from) {
  fs.mkdirSync(BIN_DIR, { recursive: true });
  if (path.resolve(from) !== path.resolve(TARGET_BIN)) fs.copyFileSync(from, TARGET_BIN);
  if (process.platform !== 'win32') fs.chmodSync(TARGET_BIN, 0o755);
}
function runCargo() {
  return new Promise((resolve) => {
    const frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    let frame = 0;
    const child = spawn('cargo', ['build', '--release', '--locked'], { cwd: ROOT, stdio: ['ignore', 'pipe', 'pipe'] });
    let stderr = '';
    child.stderr.on('data', (d) => { stderr += d.toString(); if (stderr.length > 20000) stderr = stderr.slice(-20000); });
    child.stdout.on('data', () => {});
    const timer = setInterval(() => {
      if (!COLOR) return;
      writeOut(`\r  ${teal(frames[frame++ % frames.length])} ${bold('Building Rust binary with Cargo')} ${dim('(first build can take a minute)')}   `);
    }, 90);
    child.on('error', (err) => { clearInterval(timer); resolve({ ok: false, error: err.message }); });
    child.on('close', (code) => {
      clearInterval(timer);
      if (COLOR) writeOut('\r' + ' '.repeat(78) + '\r');
      resolve({ ok: code === 0, error: code === 0 ? '' : (stderr.trim().split('\n').slice(-8).join('\n') || `cargo exited ${code}`) });
    });
  });
}
function download(url, dest, redirects = 0) {
  return new Promise((resolve, reject) => {
    if (redirects > 5) return reject(new Error('too many redirects'));
    const mod = url.startsWith('https:') ? https : http;
    const req = mod.get(url, { headers: { 'User-Agent': `hardeep-installer/${VERSION}` }, timeout: 30000 }, (res) => {
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        res.resume();
        return download(new URL(res.headers.location, url).toString(), dest, redirects + 1).then(resolve, reject);
      }
      if (res.statusCode !== 200) { res.resume(); return reject(new Error(`HTTP ${res.statusCode}`)); }
      const total = Number(res.headers['content-length'] || 0);
      let received = 0; let lastLine = '';
      const tmp = `${dest}.download`;
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      const out = fs.createWriteStream(tmp, { mode: 0o755 });
      out.on('error', (err) => { res.destroy(); try { fs.unlinkSync(tmp); } catch {} reject(err); });
      res.on('data', (chunk) => {
        received += chunk.length;
        if (COLOR && total > 0) {
          const pct = Math.min(100, Math.round((received / total) * 100));
          const cells = Math.round(pct / 10);
          const bar = '█'.repeat(cells) + '░'.repeat(10 - cells);
          const text = `\r  ${teal('↓')} ${bold('Downloading native binary')} ${teal(bar)} ${gray(pct + '%')}   `;
          if (text !== lastLine) { writeOut(text); lastLine = text; }
        }
      });
      res.pipe(out);
      out.on('finish', () => { out.close(() => {
        if (COLOR && total > 0) writeOut('\r' + ' '.repeat(78) + '\r');
        if (total > 0 && received !== total) { try { fs.unlinkSync(tmp); } catch {} return reject(new Error('incomplete download')); }
        fs.renameSync(tmp, dest); resolve();
      }); });
      res.on('error', (err) => { out.destroy(); try { fs.unlinkSync(tmp); } catch {} reject(err); });
    });
    req.on('timeout', () => { req.destroy(new Error('timeout')); });
    req.on('error', reject);
  });
}

(async () => {
  banner();
  if (isExecutable(TARGET_BIN)) {
    try { if (process.platform !== 'win32') fs.chmodSync(TARGET_BIN, 0o755); } catch {}
    step('✓', green, 'Bundled native binary', `${BIN_NAME} · ${Math.round(fs.statSync(TARGET_BIN).size / 1024)} KB`);
    line(`  ${dim('└─')} ${gray('no download needed — binary is already included in this package')}`);
    line('');
    step('✓', green, 'HarDeep ready', `run ${teal('hardeep')} or ${teal('hd')} to start`);
    line('');
    return;
  }
  const releaseCandidate = path.join(ROOT, 'target', 'release', BIN_NAME);
  const debugCandidate = path.join(ROOT, 'target', 'debug', BIN_NAME);
  const envBin = process.env.HARDEEP_BINARY;
  if (envBin && isExecutable(envBin)) {
    copyBinary(envBin);
    step('✓', green, 'Installed native binary from HARDEEP_BINARY', envBin);
  } else {
    const localCandidates = [releaseCandidate, debugCandidate];
    const staleLocal = localCandidates.some((candidate) => isExecutable(candidate) && staleSourceBuild(candidate, ROOT));
    if (staleLocal && fs.existsSync(path.join(ROOT, 'Cargo.toml'))) {
      if (COLOR) line(`  ${teal('◆')} ${bold('Rust sources changed — rebuilding native binary')}`);
      const built = await runCargo();
      if (!built.ok) fail(`could not rebuild the local Rust binary:\n${built.error}`);
      if (isExecutable(releaseCandidate)) {
        copyBinary(releaseCandidate);
        step('✓', green, 'Rebuilt local Cargo binary', path.relative(ROOT, releaseCandidate));
      }
    } else {
      for (const candidate of localCandidates) {
        if (isExecutable(candidate) && !staleSourceBuild(candidate, ROOT)) {
          copyBinary(candidate);
          step('✓', green, 'Copied local Cargo build', path.relative(ROOT, candidate));
          break;
        }
      }
    }
  }
  if (!isExecutable(TARGET_BIN) && triple && process.env.HARDEEP_NO_DOWNLOAD !== '1') {
    const asset = `hardeep-${VERSION}-${triple}${process.platform === 'win32' ? '.exe' : ''}`;
    const url = `https://github.com/Chuanhui-Zheng/HarDeep/releases/download/v${VERSION}/${asset}`;
    if (COLOR) line(`  ${teal('↓')} ${bold('Downloading native binary')} ${dim(asset)}`);
    try {
      await download(url, TARGET_BIN);
      step('✓', green, 'Downloaded native binary', asset);
    } catch (err) {
      step('!', blue, 'Prebuilt binary unavailable', err.message);
    }
  }
  if (!isExecutable(TARGET_BIN)) {
    if (COLOR) line(`  ${teal('◆')} ${bold('Building Rust binary with Cargo')} ${dim('(prebuilt asset not needed)')}`);
    const built = await runCargo();
    if (!built.ok) fail(`could not download a binary or build with Cargo:\n${built.error}`);
    const builtBin = path.join(ROOT, 'target', 'release', BIN_NAME);
    if (!isExecutable(builtBin)) fail('Cargo finished but target/release/hardeep is missing');
    copyBinary(builtBin);
    step('✓', green, 'Built Rust binary with Cargo', `v${VERSION}`);
  }
  if (!isExecutable(TARGET_BIN)) fail('native binary was not installed');
  if (process.platform !== 'win32') { try { fs.chmodSync(TARGET_BIN, 0o755); } catch {} }
  line('');
  step('✓', green, `HarDeep ${VERSION} installed`, `binary: ${path.relative(ROOT, TARGET_BIN)}`);
  step('◆', teal, 'Next', `cd into a project and run ${teal('hardeep')} or ${teal('hardeep doctor')}`);
  line('');
})().catch((err) => fail(err && err.stack ? err.stack : String(err)));
