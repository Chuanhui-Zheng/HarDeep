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

