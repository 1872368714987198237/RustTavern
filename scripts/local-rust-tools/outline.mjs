// Outline of a Rust file: top-level items (and test modules), with line ranges.
// Usage: node outline.mjs <file> [--depth N]
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import path from 'node:path';
import fs from 'node:fs';
const require = createRequire(process.env.HOME + '/.cache/rusttavern-tools/package.json');
const m = await import(pathToFileURL(require.resolve('web-tree-sitter')).href);
await m.Parser.init();
const lang = await m.Language.load(process.env.HOME + '/.cache/rusttavern-tools/node_modules/tree-sitter-wasms/out/tree-sitter-rust.wasm');
const parser = new m.Parser(); parser.setLanguage(lang);
const file = process.argv[2];
const text = fs.readFileSync(file, 'utf8');
const tree = parser.parse(text);
const filter = process.argv[3] ? new RegExp(process.argv[3]) : null;
function show(node, indent, depth) {
    for (let i = 0; i < node.namedChildCount; i++) {
        const child = node.namedChild(i);
        if (child.type === 'attribute_item' || child.type.endsWith('comment')) continue;
        const name = child.childForFieldName('name')?.text ?? '';
        const line = `${'  '.repeat(indent)}${child.startPosition.row + 1}-${child.endPosition.row + 1} ${child.type.replace('_item', '')} ${name}`;
        if (!filter || filter.test(`${child.type} ${name}`)) console.log(line);
        if (depth > 0 && (child.type === 'mod_item' || child.type === 'impl_item' || child.type === 'trait_item') && child.childForFieldName('body')) show(child.childForFieldName('body'), indent + 1, depth - 1);
    }
}
show(tree.rootNode, 0, process.argv.includes('--depth') ? Number(process.argv[process.argv.indexOf('--depth') + 1]) : 1);
console.log(`total lines: ${text.split('\n').length}`);
