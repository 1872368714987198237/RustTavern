// Copy items by name from an old version of a file into the current file,
// inserting them before a given anchor line inside the same impl block.
// Usage: node restore-items.mjs <old> <current> <names,comma> <anchor line text>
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
const [oldFile, currentFile, list, anchor] = process.argv.slice(2);
const names = list.split(',');
const oldText = fs.readFileSync(oldFile, 'utf8');
const oldLines = oldText.split('\n');
const tree = parser.parse(oldText);
const found = new Map();
const startOf = (node) => { let s = node.startPosition.row; let p = node.previousSibling; while (p && (p.type === 'attribute_item' || p.type.endsWith('comment'))) { s = p.startPosition.row; p = p.previousSibling; } return s; };
const visit = (node) => { for (let i = 0; i < node.namedChildCount; i++) { const c = node.namedChild(i); if (c.type === 'function_item' && names.includes(c.childForFieldName('name').text)) found.set(c.childForFieldName('name').text, oldLines.slice(startOf(c), c.endPosition.row + 1).join('\n')); visit(c); } };
visit(tree.rootNode);
const current = fs.readFileSync(currentFile, 'utf8');
const lines = current.split('\n');
const index = lines.findIndex((l) => l === anchor);
if (index < 0) { console.error('anchor not found'); process.exit(1); }
const block = names.map((n) => { if (!found.has(n)) { console.error('missing in old:', n); process.exit(1); } return found.get(n); }).join('\n\n');
const indent = /^\s*/.exec(lines[index])[0];
lines.splice(index, 0, block + '\n');
fs.writeFileSync(currentFile, lines.join('\n'));
console.log('restored', names.join(', '), 'before line', index + 1);
