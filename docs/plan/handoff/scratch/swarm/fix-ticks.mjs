import fs from 'node:fs';
let s = fs.readFileSync('phase2-ghi-swarm.workflow.js', 'utf8');
const lines = s.split('\n');
let fixed = 0;
for (let i = 0; i < lines.length; i++) {
  const l = lines[i];
  const target = l.startsWith('- The repository is at `$HOME/RustTavern`') || l.includes("never inside the builders' worktrees under `$HOME/.tmp-esl/wt-*`");
  if (!target) continue;
  lines[i] = l.replace(/(^|[^\\])`/g, '$1\\`');
  fixed++;
}
s = lines.join('\n');
fs.writeFileSync('phase2-ghi-swarm.workflow.js', s);
console.log('escaped lines:', fixed);
