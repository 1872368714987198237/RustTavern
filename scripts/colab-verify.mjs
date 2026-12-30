#!/usr/bin/env node
/**
 * Resilient Google Colab cloud verification driver (official google-colab-cli OAuth2).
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
const SENTINEL = '__COLAB_VERIFY_EXIT__:';

function parseArgs(argv) {
    const o = { mode: 'git', branch: 'colab/verify', remote: 'origin', session: 'builder', retries: 2, cmd: '' };
    for (let i = 0; i < argv.length; i += 1) {
        const a = argv[i];
        if (['--mode', '--branch', '--remote', '--session', '--cmd'].includes(a)) o[a.slice(2)] = argv[++i] ?? '';
        else if (a === '--retries') o.retries = Number(argv[++i] ?? 2);
        else if (['--up', '--down', '--status', '--usage', '--no-push', '--no-high-mem'].includes(a)) {
            o[a.slice(2).replace(/-([a-z])/g, (_, c) => c.toUpperCase())] = true;
        } else if (a === '--') { o.cmd = argv.slice(i + 1).join(' '); break; }
    }
    return o;
}

function buildEnv() {
    const env = { ...process.env, PYTHONUTF8: '1', PYTHONIOENCODING: 'utf-8', RICH_FORCE_TERMINAL: '0', NO_COLOR: '1' };
    if (!env.HTTPS_PROXY && !env.HTTP_PROXY) {
        env.HTTP_PROXY = 'http://127.0.0.1:7897';
        env.HTTPS_PROXY = 'http://127.0.0.1:7897';
    }
    return env;
}

function run(cmd, args, { allowFailure = false, capture = false } = {}) {
    const actual = cmd === 'colab-build' && fs.existsSync(COLAB_PY) ? 'python' : cmd;
    const finalArgs = cmd === 'colab-build' && fs.existsSync(COLAB_PY) ? [COLAB_PY, ...args] : args;
    const res = spawnSync(actual, finalArgs, { cwd: REPO_ROOT, stdio: capture ? 'pipe' : 'inherit', encoding: 'utf8', shell: false, env: buildEnv() });
    if (!allowFailure && res.status !== 0) {
        throw new Error(`Command failed (${res.status ?? 'signal'}): ${actual} ${finalArgs.join(' ')}${capture ? `\n${res.stderr || res.stdout || ''}` : ''}`);
    }
    return res;
}

function execRemoteBash(session, bashCmd) {
    const py = [
        'import os, subprocess, sys',
        `cmd = ${JSON.stringify(bashCmd)}`,
        'env = os.environ.copy()',
        'env["PATH"] = os.path.expanduser("~/.cargo/bin") + ":" + env.get("PATH", "")',
        'p = subprocess.Popen(["bash", "-lc", cmd], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)',
        'for line in p.stdout: sys.stdout.write(line); sys.stdout.flush()',
        'rc = p.wait()',
        `print(${JSON.stringify(SENTINEL)} + str(rc), flush=True)`,
    ].join('\n');
    const tmp = path.join(os.tmpdir(), `colab-verify-${process.pid}-${Date.now()}.py`);
    fs.writeFileSync(tmp, py, 'utf8');
    try {
        const res = spawnSync('colab', ['exec', '-s', session, '--timeout', '0', '-f', tmp], {
            cwd: REPO_ROOT, encoding: 'utf8', shell: false, env: buildEnv(), maxBuffer: 64 * 1024 * 1024,
        });
        const out = (res.stdout || '') + (res.stderr || '');
        let exitCode = null;
        for (const line of out.split(/\r?\n/)) {
            if (line.trim().startsWith(SENTINEL)) {
                exitCode = Number(line.trim().slice(SENTINEL.length));
            } else if (line.length > 0) {
                process.stdout.write(`${line}\n`);
            }
        }
        return exitCode ?? (res.status === 0 ? 0 : (res.status ?? 1));
    } finally {
        try { fs.unlinkSync(tmp); } catch { /* ignore */ }
    }
}

function runGitPullMode(o) {
    if (!o.cmd) throw new Error('Missing --cmd "<remote shell command>"');
    const url = run('git', ['remote', 'get-url', o.remote], { capture: true }).stdout.trim();
    if (!o.noPush) {
        console.log(`[colab-verify] pushing HEAD -> ${o.remote}/${o.branch}...`);
        run('git', ['push', '-f', o.remote, `HEAD:refs/heads/${o.branch}`]);
    }
    const esc = (s) => s.replace(/'/g, "'\\''");
    const bashCmd = [
        'set -euo pipefail',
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
        code = execRemoteBash(o.session, bashCmd);
        if (code === 0 || code === 101) break;
        if (attempt <= o.retries) {
            console.warn(`[colab-verify] attempt ${attempt} exited ${code}; ensuring VM is up & retrying...`);
            run('colab-build', ['up', '-s', o.session], { allowFailure: true });
        }
    }
    process.exitCode = code;
}

try {
    const o = parseArgs(process.argv.slice(2));
    if (o.up) run('colab-build', o.noHighMem ? ['up', '-s', o.session, '--no-high-mem'] : ['up', '-s', o.session]);
    else if (o.down) run('colab-build', ['down', '-s', o.session]);
    else if (o.status) run('colab-build', ['status', '-s', o.session]);
    else if (o.usage) run('colab-build', ['usage']);
    else if (o.mode === 'sync') {
        if (!o.cmd) throw new Error('Missing --cmd');
        const res = run('colab-build', ['run', REPO_ROOT, '-s', o.session, '--', 'bash', '-lc', `export PATH="$HOME/.cargo/bin:$PATH"; ${o.cmd}`], { allowFailure: true });
        if (res.status !== 0) process.exitCode = res.status ?? 1;
    } else if (o.mode === 'git') runGitPullMode(o);
    else throw new Error(`Unsupported --mode "${o.mode}"`);
} catch (err) {
    console.error(`[colab-verify] ${err instanceof Error ? err.message : String(err)}`);
    process.exitCode = 1;
}
