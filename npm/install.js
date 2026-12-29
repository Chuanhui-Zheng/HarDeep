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
