// Print the error / failed-test blocks of a GitHub Actions run in a readable form.
// Usage: node ci-errors.mjs <run-id> [job-name-filter-regex]
import { execFileSync } from 'node:child_process';

const repo = '1872368714987198237/RustTavern';
const runId = process.argv[2];
const jobFilter = process.argv[3] ? new RegExp(process.argv[3], 'i') : null;

function strip(text) {
    return text.replace(/\u001b\[[0-9;]*[A-Za-z]/g, '').replace(/\^\[\[[0-9;]*[A-Za-z]/g, '');
}

let raw = '';
try {
    raw = execFileSync('gh', ['run', 'view', runId, '--repo', repo, '--log-failed'], { maxBuffer: 256 * 1024 * 1024 }).toString();
} catch (error) {
    raw = error.stdout ? error.stdout.toString() : '';
    if (!raw) {
        console.log('no failed-step log available:', String(error.message).split('\n')[0]);
        process.exit(0);
    }
}

const lines = raw.split('\n').map((line) => {
    const parts = line.split('\t');
    return { job: parts[0] || '', text: strip(parts.slice(2).join('\t')).replace(/^\S+Z\s/, '') };
}).filter((entry) => !jobFilter || jobFilter.test(entry.job));

const startsBlock = (text) =>
    /^error(\[E\d+\])?:/.test(text) ||
    /^test .* \.\.\. FAILED$/.test(text) ||
    /^failures:$/.test(text) ||
    /^---- .* stdout ----$/.test(text);

const blocks = [];
let current = null;
for (const { text } of lines) {
    if (startsBlock(text)) {
        if (current) blocks.push(current);
        current = [text];
    } else if (current) {
        const interesting =
            /^\s+--> /.test(text) ||
            /help:|note:/.test(text) ||
            /panicked at|assertion|left:|right:|^\s+\||^[a-z_:]+::/.test(text) ||
            /could not compile/.test(text) ||
            /^\s+= /.test(text);
        if (interesting) current.push(text.trimEnd());
    }
}
if (current) blocks.push(current);

const seen = new Set();
let shown = 0;
for (const block of blocks) {
    const key = block.join('\n');
    if (seen.has(key)) continue;
    seen.add(key);
    if (shown >= 60) {
        console.log(`... ${blocks.length - shown} more blocks`);
        break;
    }
    shown += 1;
    console.log(block.slice(0, 30).join('\n'));
    console.log();
}
console.log('TOTAL blocks:', blocks.length, `(${shown} shown)`);
console.log(lines.map((entry) => entry.text).filter((text) => /test result:|Process completed/.test(text)).slice(-6).join('\n'));
