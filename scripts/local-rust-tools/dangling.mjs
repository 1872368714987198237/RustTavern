// Names declared only in deleted files that still appear in the remaining tree.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const names = new Set(fs.readFileSync(process.env.DELETED_NAMES ?? path.join(root, '.target/deleted-names.txt'), 'utf8').split('\n').filter(Boolean));
function walk(dir, out) {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) walk(full, out);
        else if (entry.name.endsWith('.rs')) out.push(full);
    }
    return out;
}
const hits = new Map();
for (const file of walk(path.join(root, 'crates'), [])) {
    const text = fs.readFileSync(file, 'utf8');
    const lineStarts = [0];
    for (let index = 0; index < text.length; index++) if (text.charCodeAt(index) === 10) lineStarts.push(index + 1);
    const lineOf = (index) => { let lo = 0, hi = lineStarts.length - 1; while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (lineStarts[mid] <= index) lo = mid; else hi = mid - 1; } return lo + 1; };
    const re = /[A-Za-z_][A-Za-z0-9_]*/g;
    let match;
    const seen = new Set();
    while ((match = re.exec(text))) {
        if (!names.has(match[0])) continue;
        if (!hits.has(match[0])) hits.set(match[0], []);
        const key = match[0] + '@' + file;
        if (hits.get(match[0]).length < 4 && !seen.has(key)) {
            hits.get(match[0]).push(`${path.relative(root, file)}:${lineOf(match.index)}`);
            seen.add(key);
        }
    }
}
const out = [...hits.keys()].sort().map((name) => `${name} -> ${hits.get(name).join(', ')}`);
fs.writeFileSync(path.join(root, '.target/dangling.txt'), out.join('\n') + '\n');
const files = new Set([...hits.values()].flat().map((entry) => entry.replace(/:\d+$/, '')));
console.log(`dangling names: ${hits.size}; files: ${files.size}`);
for (const file of [...files].sort()) console.log('  ' + file);
// Second pass: keep only names that are declared nowhere in the remaining tree.
const declared = new Set();
for (const file of walk(path.join(root, 'crates'), [])) {
    const text = fs.readFileSync(file, 'utf8');
    for (const match of text.matchAll(/^\s*(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum|trait|type|const|static|fn|mod)\s+([A-Za-z_][A-Za-z0-9_]*)/gm)) declared.add(match[1]);
    for (const match of text.matchAll(/^\s*(?:pub(?:\([^)]*\))?\s+)?use\s[^;]*?\b([A-Za-z_][A-Za-z0-9_]*)\s*(?:,|;|\})/gm)) declared.add(match[1]);
}
const unique = [...hits.keys()].filter((name) => !declared.has(name)).sort();
fs.writeFileSync(path.join(root, '.target/dangling-unique.txt'), unique.map((name) => `${name} -> ${hits.get(name).join(', ')}`).join('\n') + '\n');
console.log(`declared elsewhere too: ${hits.size - unique.length}; declared only in deleted files: ${unique.length}`);
