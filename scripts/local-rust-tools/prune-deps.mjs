// Remove [dependencies] entries of each crate that no source file (tests and
// build.rs included) mentions by name.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const root = REPO_ROOT + '/';
const walk = (d, o) => { if (!fs.existsSync(d)) return o; for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); if (e.isDirectory()) walk(p, o); else if (e.name.endsWith('.rs')) o.push(fs.readFileSync(p, 'utf8')); } return o; };
for (const crate of fs.readdirSync(root + 'crates')) {
    const file = root + `crates/${crate}/Cargo.toml`;
    const text = fs.readFileSync(file, 'utf8');
    const src = [...walk(root + `crates/${crate}/src`, []), ...walk(root + `crates/${crate}/tests`, []), ...(fs.existsSync(root + `crates/${crate}/build.rs`) ? [fs.readFileSync(root + `crates/${crate}/build.rs`, 'utf8')] : [])].join('\n');
    const lines = text.split('\n'); const removed = []; let section = null;
    const out = lines.filter((l) => {
        const h = /^\[([^\]]+)\]$/.exec(l.trim()); if (h) { section = h[1]; return true; }
        if (!/^dependencies$/.test(section || '')) return true;
        const m = /^([A-Za-z0-9_-]+)\s*=\s*(.*)$/.exec(l.trim()); if (!m) return true;
        const rename = /\bpackage\s*=\s*"([^"]+)"/.exec(m[2]);
        const idents = [m[1].replace(/-/g, '_'), rename ? rename[1].replace(/-/g, '_') : null].filter(Boolean);
        const used = idents.some((i) => new RegExp(`(?<![A-Za-z0-9_])${i}(?![A-Za-z0-9_])`).test(src));
        if (!used) { removed.push(m[1]); return false; }
        return true;
    });
    if (removed.length) { fs.writeFileSync(file, out.join('\n')); console.log(`${crate}: removed ${removed.join(', ')}`); }
}
