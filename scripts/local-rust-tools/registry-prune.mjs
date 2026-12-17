// Remove register!/register_sync! lines from registry.rs whose command module file is gone.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const root = path.join(path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..'), 'crates/rusttavern/src/presentation/commands');
const file = path.join(root, 'registry.rs');
const lines = fs.readFileSync(file, 'utf8').split('\n');
const keep = [];
let removed = 0;
for (const line of lines) {
    const match = /register(?:_sync)?!\(\s*registry\s*,\s*super::(\w+)::/.exec(line);
    if (match && !fs.existsSync(path.join(root, `${match[1]}.rs`))) { removed++; continue; }
    keep.push(line);
}
fs.writeFileSync(file, keep.join('\n'));
console.log(`[registry-prune] removed ${removed} line(s); ${keep.filter((l) => /register/.test(l)).length} left`);
