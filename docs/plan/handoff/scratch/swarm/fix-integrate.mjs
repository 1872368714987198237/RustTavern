import fs from 'node:fs';
let s = fs.readFileSync('swarm-integrate.workflow.js', 'utf8');
const lines = s.split('\n');
const start = lines.findIndex((l) => l.startsWith('## Your job: integrate the three branches into dev'));
const end = lines.findIndex((l) => l.startsWith('Never force-push, never rewrite history on dev'));
if (start < 0 || end < 0) throw new Error('block not found');
for (let i = start; i <= end; i++) {
  lines[i] = lines[i].replace(/(^|[^\\])`/g, '$1\\`').replace(/\$\{JSON\.stringify\(built, null, 2\)\}/g, '${JSON.stringify(built, null, 2)}');
}
s = lines.join('\n');
fs.writeFileSync('swarm-integrate.workflow.js', s);
console.log('integrator prompt escaped, lines', start, '..', end);
