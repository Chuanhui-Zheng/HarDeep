#!/usr/bin/env node
'use strict';
// Thin npm launcher for the native HarDeep binary. All application logic is Rust.
const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const root = path.resolve(__dirname, '..');
const exe = process.platform === 'win32' ? 'hardeep.exe' : 'hardeep';
const candidates = [
