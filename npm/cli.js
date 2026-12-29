#!/usr/bin/env node
'use strict';
// Thin npm launcher for the native HarDeep binary. All application logic is Rust.
const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const root = path.resolve(__dirname, '..');
const exe = process.platform === 'win32' ? 'hardeep.exe' : 'hardeep';
const candidates = [
  process.env.HARDEEP_BINARY,
  path.join(__dirname, 'bin', exe),
  path.join(root, 'target', 'release', exe),
  path.join(root, 'target', 'debug', exe),
].filter(Boolean);

let binary = null;
for (const candidate of candidates) {
  try {
    if (fs.statSync(candidate).isFile()) { binary = candidate; break; }
  } catch { /* try next */ }
}

if (!binary) {
  const p = (...parts) => path.join(...parts);
  console.error('HarDeep native binary is not installed.');
  console.error('Run `npm rebuild hardeep` (or `node ' + p(__dirname, 'install.js') + '`) to fetch/build it,');
  console.error('or install the Rust binary with `cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.9.1 --locked`.');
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
