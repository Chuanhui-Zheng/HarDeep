#!/usr/bin/env node
'use strict';
// Thin npm launcher for the native HarDeep binary. All application logic is Rust.
const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const root = path.resolve(__dirname, '..');
const exe = process.platform === 'win32' ? 'hardeep.exe' : 'hardeep';

function findBinary() {
  const candidates = [
    process.env.HARDEEP_BINARY,
    path.join(__dirname, 'bin', exe),
    path.join(root, 'target', 'release', exe),
    path.join(root, 'target', 'debug', exe),
  ].filter(Boolean);
  for (const candidate of candidates) {
    try {
      if (fs.statSync(candidate).isFile()) return candidate;
    } catch { /* try next */ }
  }
  return null;
}

// Local workspace installs (npm install -g ./repo or npm link) point at the
// repository and may reuse its target/ build. If Rust sources changed since the
// last release build, rebuild before launching so a git pull is not masked by a
// stale executable.
function newestSourceMtime(dir) {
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
function staleRepoBinary(file) {
  try {
    if (!fs.statSync(file).isFile()) return false;
    return newestSourceMtime(root) > fs.statSync(file).mtimeMs + 1000;
  } catch { return false; }
}
const releaseBuild = path.join(root, 'target', 'release', exe);
if (fs.existsSync(path.join(root, 'Cargo.toml')) && staleRepoBinary(releaseBuild)) {
  console.error(`HarDeep: Rust sources are newer than ${path.relative(root, releaseBuild)} — rebuilding native binary...`);
  const build = spawnSync('cargo', ['build', '--release', '--locked'], { cwd: root, stdio: 'inherit' });
  if (build.error || build.status !== 0) {
    console.error('Failed to rebuild HarDeep after source changes. Run `cargo build --release --locked` in the repository and retry.');
    process.exit(build.status === null ? 1 : build.status);
  }
}

// Global installs from git URLs cannot rely on npm lifecycle scripts:
// recent npm versions run git-dependency preparation in a temporary clone and
// inherit `global`, which leaves the installed package pointing at a deleted
// directory. Prepare the binary lazily on first launch instead.
let binary = findBinary();
if (!binary) {
  const installer = path.join(__dirname, 'install.js');
  const result = spawnSync(process.execPath, [installer], { stdio: 'inherit' });
  if (result.error) {
    console.error(`Failed to run HarDeep installer: ${result.error.message}`);
    process.exit(1);
  }
  if (result.status !== 0) {
    console.error(`HarDeep installer failed (exit ${result.status === null ? 'unknown' : result.status}).`);
    console.error(`Run \`node ${installer}\` manually to fetch/build the native binary.`);
    process.exit(result.status || 1);
  }
  binary = findBinary();
}

if (!binary) {
  const p = (...parts) => path.join(...parts);
  console.error('HarDeep native binary is not installed.');
  console.error('Run `node ' + p(__dirname, 'install.js') + '` to fetch/build it,');
  console.error('or install the Rust binary with `cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.7.4 --locked`.');
  process.exit(127);
}

if (process.platform !== 'win32') {
  try { fs.chmodSync(binary, 0o755); } catch { /* best effort */ }
}

const result = spawnSync(binary, process.argv.slice(2), { stdio: 'inherit' });
if (result.error) {
  console.error(`Failed to launch HarDeep: ${result.error.message}`);
  process.exit(1);
}
if (result.signal) {
  process.kill(process.pid, result.signal);
}
process.exit(result.status === null ? 1 : result.status);
