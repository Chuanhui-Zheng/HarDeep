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

