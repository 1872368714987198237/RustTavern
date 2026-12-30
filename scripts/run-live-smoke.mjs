#!/usr/bin/env node
/**
 * Spawns a local `rusttavern` binary against an isolated temporary data directory,
 * waits for `/api/v1/health`, runs `scripts/api-v1-smoke.mjs`, and tears down cleanly.
 */
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const BIN = process.argv[2] ?? path.join(REPO_ROOT, 'target', 'debug', process.platform === 'win32' ? 'rusttavern.exe' : 'rusttavern');
const PORT = Number(process.argv[3] ?? 18099);
const BASE = `http://127.0.0.1:${PORT}`;
const TMP_DIR = fs.mkdtempSync(path.join(os.tmpdir(), 'rusttavern-smoke-'));
const LOG_PATH = path.join(TMP_DIR, 'server.log');
const logFd = fs.openSync(LOG_PATH, 'w');

const server = spawn(BIN, ['--host', '127.0.0.1', '--port', String(PORT), '--data-root', TMP_DIR, '--resources', REPO_ROOT], {
    cwd: REPO_ROOT,
    stdio: ['ignore', logFd, logFd],
});

async function waitForHealth() {
    for (let i = 0; i < 60; i += 1) {
        if (server.exitCode !== null) {
            throw new Error(`rusttavern exited early (${server.exitCode}):\n${fs.readFileSync(LOG_PATH, 'utf8')}`);
        }
        try {
            const res = await fetch(`${BASE}/api/v1/health`);
            if (res.ok) return;
        } catch { /* retry */ }
        await new Promise((r) => setTimeout(r, 250));
    }
    throw new Error(`Timed out waiting for ${BASE}/api/v1/health:\n${fs.readFileSync(LOG_PATH, 'utf8')}`);
}

try {
    await waitForHealth();
    const smoke = spawnSync(process.execPath, [path.join(REPO_ROOT, 'scripts', 'api-v1-smoke.mjs'), '--base', BASE], {
        cwd: REPO_ROOT,
        stdio: 'inherit',
    });
    if (smoke.status !== 0) {
        console.error('--- server.log tail ---\n' + fs.readFileSync(LOG_PATH, 'utf8').slice(-2000));
        process.exitCode = smoke.status ?? 1;
    }
} finally {
    try { server.kill('SIGKILL'); } catch { /* ignore */ }
    try { fs.closeSync(logFd); } catch { /* ignore */ }
    try { fs.rmSync(TMP_DIR, { recursive: true, force: true }); } catch { /* ignore */ }
}
