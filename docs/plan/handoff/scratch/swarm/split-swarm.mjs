import fs from 'node:fs';
const s = fs.readFileSync('phase2-ghi-swarm.workflow.js', 'utf8');
const between = (a, b) => { const i = s.indexOf(a), j = s.indexOf(b, i); if (i < 0 || j < 0) throw new Error('marker ' + a.slice(0, 30)); return s.slice(i, j); };
const meta = between('export const meta', 'const BUILD_RESULT');
const schemas = between('const BUILD_RESULT', 'const COMMON');
const common = between('const COMMON', 'const STEP_G');
const stepG = between('const STEP_G', 'const STEP_H');
const stepH = between('const STEP_H', 'const STEP_I');
const stepI = between('const STEP_I', 'const steps = [');
const opts = `agentType: 'general-purpose', schema: BUILD_RESULT, model: 'zai-coding-cn/glm-5.4', effort: 'max'`;
for (const [key, text] of [['g', stepG], ['h', stepH], ['i', stepI]]) {
  const single = `${meta}${schemas}${common}${text}
phase('Build')
const result = await agent(\`\${COMMON}\n\${STEP_${key.toUpperCase()}}\n\nYour step key is "${key}": your branch is agent/${key}.\`, { label: 'build:${key}', phase: 'Build', ${opts} })
return { built: result ? [{ ...result, key: '${key}' }] : [] }
`;
  fs.writeFileSync(`swarm-${key}.workflow.js`, single);
}
// integrator: takes the builders' reports as args
const integrator = `${meta}${schemas}${common}
const built = Array.isArray(args) ? args : []
log(\`Integrating \${built.length} builder reports into dev\`)
phase('Integrate')
const integratePrompt = \`\${COMMON}

## Your job: integrate the three branches into dev
You are the integrator. You work in the MAIN checkout (\`$HOME/RustTavern\`, branch \`dev\`) — never inside the builders' worktrees under \`$HOME/.tmp-esl/wt-*\`; after the merge, remove them (\`git -C $HOME/RustTavern worktree remove --force $HOME/.tmp-esl/wt-g\`, same for h and i) and delete the local \`agent/*\` branches (leave the remote ones). The three builders finished steps G, H and I on branches \`agent/g\`, \`agent/h\`, \`agent/i\` and pushed them. Their reports:

\${JSON.stringify(built, null, 2)}

Do this, in order:
1. \`git -C $HOME/RustTavern status\` must be clean; \`git fetch origin\`. Read each branch's commits (\`git log --oneline dev..origin/agent/x\`) and its diff (\`git diff dev...origin/agent/x --stat\`).
2. Merge in the order I, H, G (smallest first): \`git merge --no-ff origin/agent/i\` etc. Resolve conflicts yourself; the expected hot spots are the route table and \`DATA_ROUTES\` (length in the type) in \`crates/rusttavern/src/server/api/mod.rs\`, \`docs/api/v1.md\`, \`scripts/api-v1-smoke.mjs\`, \`crates/tt-application/src/services/mod.rs\`, \`crates/tt-ports/src/lib.rs\`, \`crates/rusttavern/src/app/state.rs\`, \`app/composition/services/mod.rs\`, \`Cargo.toml\` files. Keep every branch's lines. If a builder's report says \`green: false\`, its branch is still merged — fix what it left in step 4.
3. Wire what the builders left for you: H's \`GenerationControl\` port (in tt-ports) must be implemented by G's generation service and registered in the composition so that \`/trigger\`, \`/impersonate\`, \`/abort\` work (replace H's \`NoGeneration\`). If G's assembler/counter needs H's or I's pieces (ts-rs derives on G's new DTOs), add them. Then run every local gate (see the list above) and the full Node test suite; fix until green locally.
4. \`git push origin dev\`. Then read CI on dev (\`gh run list --branch dev --workflow CI --limit 1\`) and fix until the run is green, with the same discipline: local gates before every push, \`&&\` chains, read whether a failure is code or expectation. Expect 3–10 rounds; that is normal. When green: \`gh workflow run termux-dev.yml --ref dev\`, poll it (\`gh run list --workflow termux-dev.yml --limit 1\`) until it succeeds.
5. Update the docs in Chinese: \`docs/plan/phase2-worklog.md\` (a section per step G/H/I with what was built, files, endpoints, what the first CI rounds found, what is deferred; update the "一句话现状", "怎么确认现状" and "下一步" sections), \`docs/plan/rewrite.md\` §10.1 (current state: Phase 2 G–I done or not, with run ids) and §11.2 (mark G, H, I with one paragraph each), then \`cp docs/plan/rewrite.md $HOME/RustTavern-plan.md\`. Commit the docs with \`[skip ci]\` in the message and push.
6. Return the structured result. In \`open_issues\` list honestly anything not finished (for example the Function Calling loop, if G deferred it).

Never force-push, never rewrite history on dev, never touch the live installation, never run cargo.\`
const integration = await agent(integratePrompt, { label: 'integrate', phase: 'Integrate', agentType: 'general-purpose', schema: INTEGRATE_RESULT, model: 'zai-coding-cn/glm-5.4', effort: 'max' })
return { built, integration }
`;
fs.writeFileSync('swarm-integrate.workflow.js', integrator);
console.log('wrote swarm-g/h/i and swarm-integrate');
