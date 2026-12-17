// Remove top-level items from a Rust file by name (with the attributes and
// `///` docs attached above, and any `impl` block for that type).
// Usage: node rm-items.mjs <file> <name>[,<name>...]
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import fs from 'node:fs';
const require = createRequire(process.env.HOME + '/.cache/rusttavern-tools/package.json');
const m = await import(pathToFileURL(require.resolve('web-tree-sitter')).href);
await m.Parser.init();
const lang = await m.Language.load(process.env.HOME + '/.cache/rusttavern-tools/node_modules/tree-sitter-wasms/out/tree-sitter-rust.wasm');
const parser = new m.Parser(); parser.setLanguage(lang);
const [file, list] = process.argv.slice(2);
const names = new Set(list.split(',').map((name) => name.trim()).filter(Boolean));
const text = fs.readFileSync(file, 'utf8');
const lines = text.split('\n');
const tree = parser.parse(text);
const root = tree.rootNode;
const ranges = [];
// Items at any depth (methods inside `impl`, tests inside `mod tests`), so the
// search recurses; ranges never nest for distinct names, and a parent that
// matches takes its children with it.
function visitContainer(container) {
    for (let index = 0; index < container.namedChildCount; index++) {
    const node = container.namedChild(index);
    if (node.type === 'attribute_item' || node.type.endsWith('comment')) continue;
    const name = node.childForFieldName('name')?.text ?? '';
    const typeText = node.childForFieldName('type')?.text ?? '';
    const traitText = node.childForFieldName('trait')?.text ?? '';
    const match = names.has(name) || (node.type === 'impl_item' && (names.has(typeText) || names.has(traitText)));
    if (!match) {
        const body = node.childForFieldName('body');
        if (body) visitContainer(body);
        continue;
    }
    let start = node.startPosition.row;
    // Attributes and outer docs belong to the item below them.
    let previous = node.previousSibling;
    while (previous && (previous.type === 'attribute_item' || previous.type === 'line_doc_comment' || previous.type === 'block_doc_comment')) {
        start = previous.startPosition.row;
        previous = previous.previousSibling;
    }
    let end = node.endPosition.row;
    // A blank line following the item goes with it.
    if (lines[end + 1] === '') end++;
    ranges.push([start, end, name || typeText]);
    }
}
visitContainer(root);
// Also `use` statements that mention any of the names.
for (let index = 0; index < root.namedChildCount; index++) {
    const node = root.namedChild(index);
    if (node.type !== 'use_declaration') continue;
    if ([...names].some((name) => new RegExp(`(?<![A-Za-z0-9_])${name}(?![A-Za-z0-9_])`).test(node.text))) {
        ranges.push([node.startPosition.row, node.endPosition.row, 'use ' + node.text.slice(0, 60)]);
    }
}
ranges.sort((a, b) => b[0] - a[0]);
for (const [start, end] of ranges) lines.splice(start, end - start + 1);
fs.writeFileSync(file, lines.join('\n'));
const missing = [...names].filter((name) => !ranges.some((range) => range[2] === name));
console.log(`[rm-items] ${file.split('/').slice(-2).join('/')}: removed ${ranges.length} range(s): ${ranges.map((range) => range[2]).join(', ')}${missing.length ? ` | NOT FOUND: ${missing.join(', ')}` : ''}`);
