// pub items (in any module) of a crate that nothing outside tests references.
// Usage: node deadpub.mjs <crate src dir> [more dirs that may reference]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const [dir, ...extraDirs] = process.argv.slice(2);
const root = REPO_ROOT + '/';
function walk(d, o) { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); if (e.isDirectory()) walk(p, o); else if (e.name.endsWith('.rs')) o.push(p); } return o; }
const stripTests = (t) => t.replace(/\n#\[cfg\(test\)\]\nmod tests \{[\s\S]*$/, '\n');
const files = walk(root + dir, []);
const texts = files.map((f) => [f, stripTests(fs.readFileSync(f, 'utf8'))]);
const refs = [...files, ...extraDirs.flatMap((d) => walk(root + d, []))].map((f) => stripTests(fs.readFileSync(f, 'utf8'))).join('\n');
const out = [];
for (const [f, t] of texts) {
    for (const m of t.matchAll(/^\s*pub(?:\([a-z:]+\))?\s+(?:const\s+|async\s+)?(fn|struct|enum|const|static|type|trait)\s+([A-Za-z_][A-Za-z0-9_]*)/gm)) {
        const n = m[2];
        const uses = (refs.match(new RegExp(`(?<![A-Za-z0-9_])${n}(?![A-Za-z0-9_])`, 'g')) || []).length;
        if (uses <= 1) out.push(`${path.relative(root, f)}: ${m[1]} ${n}`);
    }
}
console.log(out.length ? out.join('\n') : '(none)');
