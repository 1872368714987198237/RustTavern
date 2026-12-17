// Imports a file only uses inside its #[cfg(test)] module(s) are unused in
// the normal build. Usage: node unused-non-test.mjs <file>...
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const require = createRequire(process.env.HOME + '/.cache/rusttavern-tools/package.json');
const m = await import(pathToFileURL(require.resolve('web-tree-sitter')).href);
await m.Parser.init();
const lang = await m.Language.load(process.env.HOME + '/.cache/rusttavern-tools/node_modules/tree-sitter-wasms/out/tree-sitter-rust.wasm');
const parser = new m.Parser(); parser.setLanguage(lang);
const count = (text, word) => (text.match(new RegExp(`(?<![A-Za-z0-9_])${word}(?![A-Za-z0-9_])`, 'g')) || []).length;
for (const file of process.argv.slice(2)) {
    if (!fs.existsSync(file)) continue;
    const text = fs.readFileSync(file, "utf8");
    const tree = parser.parse(text);
    const testRanges = [];
    const uses = [];
    const visit = (node, inTest) => {
        for (let i = 0; i < node.namedChildCount; i++) {
            const c = node.namedChild(i);
            if (c.type === 'attribute_item' && /cfg\(test\)/.test(c.text)) { const next = node.namedChild(i + 1); if (next) testRanges.push([next.startPosition.row, next.endPosition.row]); }
            const isTest = inTest || testRanges.some(([a, b]) => c.startPosition.row >= a && c.endPosition.row <= b);
            if (c.type === 'use_declaration' && !isTest) {
                if (!/^\s*pub\b/.test(c.text)) {
                    const names = [...c.text.matchAll(/([A-Za-z_][A-Za-z0-9_]*)(?:\s+as\s+([A-Za-z_][A-Za-z0-9_]*))?\s*(?:,|\}|;)/g)].map((x) => x[2] || x[1]);
                    uses.push({ names: names.filter((n) => !['self', 'super', 'crate'].includes(n)), row: c.startPosition.row, text: c.text });
                }
            } else if (c.type === 'attribute_item' && /cfg\(test\)/.test(c.text) && c.startPosition.row > 0) { /* handled above */ }
            if (c.namedChildCount > 0 && c.type !== 'use_declaration') visit(c, isTest);
        }
    };
    visit(tree.rootNode, false);
    // remove test ranges and use statements from the text, then count
    let body = text.split('\n').filter((_, index) => !testRanges.some(([a, b]) => index >= a && index <= b)).join('\n');
    for (const u of uses) body = body.replace(u.text, '');
    const dead = [];
    for (const u of uses) for (const n of u.names) if (count(body, n) === 0) dead.push(`${file.split('/').slice(-3).join('/')}:${u.row + 1}: ${n}`);
    for (const d of dead) console.log(d);
}
