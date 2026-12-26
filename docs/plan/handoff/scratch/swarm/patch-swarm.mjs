import fs from 'node:fs';
let s = fs.readFileSync('phase2-ghi-swarm.workflow.js', 'utf8');
const rep = (a, b) => { if (!s.includes(a)) { console.error('MISSING', a.slice(0, 70)); process.exit(1); } s = s.replace(a, () => b); };
const lines = s.split('\n');
const at = lines.findIndex((l) => l.startsWith('## Branch protocol (you are in your own git worktree;'));
if (at < 0 || !lines[at + 1].startsWith('- First thing:')) { console.error('protocol lines not found'); process.exit(1); }
const protocol = [
  '## Branch protocol (your own git worktree)',
  '- The repository is at `$HOME/RustTavern` on branch `dev`; your cwd may or may not be inside it. First thing, make your own worktree from the dev head and work ONLY there: `mkdir -p $HOME/.tmp-esl && cd $HOME/RustTavern && git status --short | wc -l` (must print 0) `&& git fetch origin && git worktree add $HOME/.tmp-esl/wt-<step> -b agent/<step> origin/dev && cd $HOME/.tmp-esl/wt-<step>`. If the branch or the directory already exists from an earlier attempt, remove the worktree (`git -C $HOME/RustTavern worktree remove --force $HOME/.tmp-esl/wt-<step>; git -C $HOME/RustTavern branch -D agent/<step>`) and start over. Every shell command below runs inside `$HOME/.tmp-esl/wt-<step>` — start each command with `cd $HOME/.tmp-esl/wt-<step> &&`, because each command starts in the harness cwd.',
];
lines.splice(at, 2, ...protocol);
s = lines.join('\n');
rep("      isolation: 'worktree',\n", '');
s = s.replace('— not in a worktree. Three builders finished', "— never inside the builders' worktrees under `$HOME/.tmp-esl/wt-*`; after the merge, remove them (`git -C $HOME/RustTavern worktree remove --force $HOME/.tmp-esl/wt-g`, same for h and i) and delete the local `agent/*` branches (leave the remote ones). Three builders finished");
rep("log('Three builders start, each in its own worktree on branch agent/g, agent/h, agent/i')", "log('Three builders start, each making its own worktree on branch agent/g, agent/h, agent/i')");
rep('each in its own git worktree on branch agent/<step>, pushing only that branch and reading CI on it', 'each makes its own git worktree on branch agent/<step>, pushes only that branch, reads CI on it');
if (s.includes('worktrees under `$HOME/.tmp-esl/wt-*`') && !s.includes("isolation: 'worktree'")) { fs.writeFileSync('phase2-ghi-swarm.workflow.js', s); console.log('patched'); } else { console.error('patch incomplete'); process.exit(1); }
