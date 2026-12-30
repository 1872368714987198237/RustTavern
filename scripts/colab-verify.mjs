#!/usr/bin/env node
/**
 * Resilient Google Colab cloud verification driver (official colab-build / OAuth2).
 * Default `--mode git` pushes tiny incremental git deltas to `colab/verify` and
 * runs `git fetch && git reset --hard` inside the persistent Colab VM while
 * preserving `/content/colab-builds/rusttavern/target` and `~/.cargo`.
 */
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const REMOTE_DIR = '/content/colab-builds/rusttavern';
const COLAB_PY = path.join(os.homedir(), '.gemini', 'config', 'plugins', 'colab-builder', 'scripts', 'colab_build.py');

function parseArgs(argv) {
    const o = { mode: 'git', branch: 'colab/verify', remote: 'origin', retries: 2, cmd: '' };
    for (let i = 0; i < argv.length; i += 1) {
        const a = argv[i];
        if (['--mode', '--branch', '--remote', '--cmd'].includes(a)) o[a.slice(2)] = argv[++i] ?? '';
        else if (a === '--retries') o.retries = Number(argv[++i] ?? 2);
        else if (['--up', '--down', '--status', '--usage', '--no-push', '--no-high-mem'].includes(a)) {
            o[a.slice(2).replace(/-([a-z])/g, (_, c) => c.toUpperCase())] = true;
        } else if (a === '--') { o.cmd = argv.slice(i + 1).join(' '); break; }
    }
    return o;
}

function run(cmd, args, { allowFailure = false, capture = false } = {}) {
    let actual = cmd;
    let finalArgs = args;
    if (cmd === 'colab-build' && fs.existsSync(COLAB_PY)) {
        actual = 'python';
        finalArgs = [COLAB_PY, ...args];
    }
    const res = spawnSync(actual, finalArgs, {
        cwd: REPO_ROOT,
        stdio: capture ? 'pipe' : 'inherit',
        encoding: 'utf8',
        shell: false,
        env: { ...process.env, PYTHONUTF8: '1', PYTHONIOENCODING: 'utf-8' },
    });
    if (!allowFailure && res.status !== 0) {
        const detail = capture ? `\n${res.stderr || res.stdout || ''}` : '';
        throw new Error(`Command failed (${res.status ?? 'signal'}): ${actual} ${finalArgs.join(' ')}${detail}`);
    }
    return res;
}

function runGitPullMode(o) {
    if (!o.cmd) throw new Error('Missing --cmd "<remote shell command>"');
    const url = run('git', ['remote', 'get-url', o.remote], { capture: true }).stdout.trim();
    if (!o.noPush) {
        console.log(`[colab-verify] pushing HEAD -> ${o.remote}/${o.branch}...`);
        run('git', ['push', '-f', o.remote, `HEAD:refs/heads/${o.branch}`]);
    }
    const esc = (s) => s.replace(/'/g, "'\\''");
    const script = [
        'set -euo pipefail',
        'export PATH="$HOME/.cargo/bin:$PATH"',
        `mkdir -p "${REMOTE_DIR}" && cd "${REMOTE_DIR}"`,
        `if [ ! -d .git ]; then git init -q && git remote add origin '${esc(url)}'; else git remote set-url origin '${esc(url)}'; fi`,
        `git fetch --depth 1 origin '${esc(o.branch)}'`,
        'git reset --hard FETCH_HEAD',
        'git clean -fd -e target -e web/node_modules -e node_modules',
        o.cmd,
    ].join(' && ');

    let code = 1;
    for (let attempt = 1; attempt <= o.retries + 1; attempt += 1) {
        console.log(`[colab-verify] remote git-pull run (attempt ${attempt}/${o.retries + 1})...`);
        const res = run('colab-build', ['run', REPO_ROOT, '--no-sync', '--', 'bash', '-lc', script], { allowFailure: true });
        if (res.status === 0) return;
        code = res.status ?? 1;
        if (attempt <= o.retries) {
            console.warn(`[colab-verify] attempt ${attempt} exited ${code}; checking VM & retrying...`);
            run('colab-build', ['up'], { allowFailure: true });
        }
    }
    process.exitCode = code;
}

try {
    const o = parseArgs(process.argv.slice(2));
    if (o.up) run('colab-build', o.noHighMem ? ['up', '--no-high-mem'] : ['up']);
    else if (o.down) run('colab-build', ['down']);
    else if (o.status) run('colab-build', ['status']);
    else if (o.usage) run('colab-build', ['usage']);
    else if (o.mode === 'sync') {
        if (!o.cmd) throw new Error('Missing --cmd');
        const res = run('colab-build', ['run', REPO_ROOT, '--', 'bash', '-lc', `export PATH="$HOME/.cargo/bin:$PATH"; ${o.cmd}`], { allowFailure: true });
        if (res.status !== 0) process.exitCode = res.status ?? 1;
    } else if (o.mode === 'git') runGitPullMode(o);
    else throw new Error(`Unsupported --mode "${o.mode}"`);
} catch (err) {
    console.error(`[colab-verify] ${err instanceof Error ? err.message : String(err)}`);
    process.exitCode = 1;
}
