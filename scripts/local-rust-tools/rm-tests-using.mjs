// Remove #[test] functions in a file whose body references any of the names.
// Usage: node rm-tests-using.mjs <file> <name>[,<name>...]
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
const [file, list] = process.argv.slice(2);
const names = list.split(',').map((name) => name.trim()).filter(Boolean);
const text = fs.readFileSync(file, 'utf8');
const lines = text.split('\n');
const tree = parser.parse(text);
const ranges = [];
const visit = (node) => {
    for (let i = 0; i < node.namedChildCount; i++) {
        const child = node.namedChild(i);
        if (child.type === 'function_item') {
            let prev = child.previousSibling; let isTest = false; let start = child.startPosition.row;
            while (prev && prev.type === 'attribute_item') { if (/test/.test(prev.text)) isTest = true; start = prev.startPosition.row; prev = prev.previousSibling; }
            if (isTest && names.some((name) => new RegExp(`(?<![A-Za-z0-9_])${name}(?![A-Za-z0-9_])`).test(child.text))) {
                let end = child.endPosition.row; if (lines[end + 1] === '') end++;
                ranges.push([start, end, child.childForFieldName('name').text]);
            }
            continue;
        }
        visit(child);
    }
};
visit(tree.rootNode);
ranges.sort((a, b) => b[0] - a[0]);
for (const [start, end] of ranges) lines.splice(start, end - start + 1);
fs.writeFileSync(file, lines.join('\n'));
console.log(`[rm-tests-using] ${file.split('/').pop()}: removed ${ranges.length}: ${ranges.map((r) => r[2]).join(', ')}`);
