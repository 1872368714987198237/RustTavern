// Remove feature modules from the Rust workspace without a compiler:
//   node rm-feature.mjs <name>[,<name>...]
// For every <name>: deletes crates/**/src/**/<name>.rs or .../<name>/ (git rm),
// then removes the matching `mod <name>;` lines together with the attributes
// and `///` docs attached directly above them. Afterwards run
//   node scripts/local-rust-check.mjs --fix-uses --deleted <same names>
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const names = process.argv[2].split(',').map((name) => name.trim()).filter(Boolean);

function walk(dir, out) {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) walk(full, out);
        else if (entry.name.endsWith('.rs')) out.push(full);
    }
    return out;
}

const targets = [];
for (const name of names) {
    for (const crate of fs.readdirSync(path.join(root, 'crates'))) {
        const src = path.join(root, 'crates', crate, 'src');
        if (!fs.existsSync(src)) continue;
        const asFile = path.join(src, name + '.rs');
        const asDir = path.join(src, name);
        // The module can sit at any depth: search by walking.
        const found = [];
        (function find(dir) {
            for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
                const full = path.join(dir, entry.name);
                if (entry.isDirectory()) {
                    if (entry.name === name) found.push(full);
                    else find(full);
                } else if (entry.name === name + '.rs') found.push(full);
            }
        })(src);
        for (const full of found) {
            if (full.endsWith(name + '.rs') && path.basename(path.dirname(full)) === name) continue; // foo/foo.rs oddity
            targets.push(full);
        }
    }
}

let removedFiles = 0;
let removedLines = 0;
for (const target of targets) {
    if (fs.existsSync(target)) {
        const isDir = fs.statSync(target).isDirectory();
        const files = isDir ? walk(target, []) : [target];
        for (const file of files) removedLines += fs.readFileSync(file, 'utf8').split('\n').length;
        removedFiles += files.length;
        execFileSync('git', ['rm', '-r', '-q', '-f', path.relative(root, target)], { cwd: root, stdio: 'inherit' });
    }
}

// `mod name;` declarations and what is attached above them.
let removedMods = 0;
for (const file of walk(path.join(root, 'crates'), [])) {
    const lines = fs.readFileSync(file, 'utf8').split('\n');
    const pattern = new RegExp(`^\\s*(pub(\\([a-zA-Z:]+\\))?\\s+)?mod (${names.join('|')});\\s*(//.*)?$`);
    for (let index = lines.length - 1; index >= 0; index--) {
        if (!pattern.test(lines[index])) continue;
        let top = index;
        while (top > 0 && /^\s*(#\[.*\]\s*|\/\/\/.*)$/.test(lines[top - 1])) top--;
        lines.splice(top, index - top + 1);
        removedMods++;
    }
    fs.writeFileSync(file, lines.join('\n'));
}
console.log(`[rm-feature] ${names.join(', ')}: ${removedFiles} file(s), ${removedLines} lines; ${removedMods} mod declaration(s) removed`);
