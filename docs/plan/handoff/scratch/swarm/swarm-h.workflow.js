export const meta = {
  name: 'phase2-ghi-swarm',
  description: 'Build G (generation state machine + SSE), H (first slash commands) and I (ignored tests + ts-rs export) in parallel worktrees, each with its own CI loop, then integrate into dev',
  phases: [
    { title: 'Build', detail: 'one agent per step; each makes its own git worktree on branch agent/<step>, pushes only that branch, reads CI on it' },
    { title: 'Integrate', detail: 'merge the three branches into dev, resolve conflicts, push, fix CI until green, update the plan' },
  ],
}

const BUILD_RESULT = {
  type: 'object',
  properties: {
    step: { type: 'string' },
    branch: { type: 'string' },
    green: { type: 'boolean', description: 'true only when the CI run on your branch concluded success' },
    green_run_id: { type: 'string', description: 'the run id of the green run, or the last run id if not green' },
    summary: { type: 'string', description: 'what was built, in plain words, 150-300 words' },
    files: { type: 'array', items: { type: 'string' }, description: 'files added or changed, repo-relative' },
    shared_file_edits: { type: 'string', description: 'exactly what you changed in shared files (route table, docs/api/v1.md, smoke script, services/mod.rs, composition, tt-ports/src/lib.rs, Cargo.toml)' },
    deferred: { type: 'string', description: 'what you left out or stubbed, and why' },
    notes_for_integrator: { type: 'string', description: 'anything the integrator must know to merge and wire your work' },
  },
  required: ['step', 'branch', 'green', 'green_run_id', 'summary', 'files', 'shared_file_edits', 'deferred', 'notes_for_integrator'],
}

const INTEGRATE_RESULT = {
  type: 'object',
  properties: {
    green: { type: 'boolean' },
    dev_head: { type: 'string', description: 'the commit sha dev ended on' },
    green_run_id: { type: 'string' },
    termux_run_id: { type: 'string' },
    summary: { type: 'string' },
    conflicts_resolved: { type: 'string' },
    open_issues: { type: 'string' },
  },
  required: ['green', 'dev_head', 'green_run_id', 'summary', 'conflicts_resolved', 'open_issues'],
}

const COMMON = `
You are one of three workers building Phase 2 of RustTavern in parallel. RustTavern is a Rust rewrite of a SillyTavern fork (repo github.com/1872368714987198237/RustTavern, default working branch \`dev\`). You are running on the owner's Android phone through Termux.

## Hard rules (breaking any of these is worse than being slow)
- NEVER run cargo, rustc, rustup, or install anything. The phone cannot compile Rust. Compilation happens only on GitHub Actions.
- NEVER push to \`dev\` or \`main\`. You work ONLY on your own branch (see protocol) and push only that branch.
- NEVER touch \`~/tauritavern-termux-arm64\` (the owner's live installation). Do not read its data either.
- NEVER write out the contents of the user's regex rules (the scripts in their settings) anywhere — not in code, docs, tests or messages. If you need to refer to them, say "the user's N rules".
- Edit source with the \`edit\` tool, or with a Node script that uses \`s.replace(a, () => b)\` (a function as the replacement). A bare string replacement treats \`$$\`, \`$\&\`, \`$1\`, \`$<...>\` as patterns and corrupts Rust source — this has happened twice.
- Chain shell commands with \`&&\` so a failed edit script never lets a later \`git push\` run. Check that every "edited ..." line actually appeared.
- Use let-chains freely (edition 2024). Clippy runs with \`-D warnings\`: no unused imports, unused \`mut\`, needless borrows, \`.ok().expect()\`, items after the test module, etc. Tests: \`#[tokio::test]\` for async (never together with \`#[test]\`), \`#[test]\` otherwise. A format string needs \`{{\` for a literal brace.
- Commit often (local commits are free). Write code comments and doc comments in English; docs under \`docs/\` in Chinese.

## Read first, in this order
1. \`AGENTS.md\` (workspace rules; the sections 推送纪律, 本地校验不是编译器, 改源码的工具 are there because of past mistakes)
2. \`docs/plan/phase2-worklog.md\` (what steps A–F built, with file paths; the "首轮编译的记录" section lists the kind of bugs the first compile found)
3. \`docs/plan/rewrite.md\`: §0, §1.3, §10, §11.2 (the step table and the notes under it), §11.7 (token counting)
4. \`docs/api/v1.md\` (the /api/v1 conventions and the existing endpoints), \`docs/architecture/BackendStructure.md\` (crate boundaries)
5. The code your step touches (listed below), and the legacy JavaScript that is the spec (under \`src/scripts/\`).

## Branch protocol (your own git worktree)
- The repository is at \`$HOME/RustTavern\` on branch \`dev\`; your cwd may or may not be inside it. First thing, make your own worktree from the dev head and work ONLY there: \`mkdir -p $HOME/.tmp-esl && cd $HOME/RustTavern && git status --short | wc -l\` (must print 0) \`&& git fetch origin && git worktree add $HOME/.tmp-esl/wt-<step> -b agent/<step> origin/dev && cd $HOME/.tmp-esl/wt-<step>\`. If the branch or the directory already exists from an earlier attempt, remove the worktree (\`git -C $HOME/RustTavern worktree remove --force $HOME/.tmp-esl/wt-<step>; git -C $HOME/RustTavern branch -D agent/<step>\`) and start over. Every shell command below runs inside \`$HOME/.tmp-esl/wt-<step>\` — start each command with \`cd $HOME/.tmp-esl/wt-<step> &&\`, because each command starts in the harness cwd.
- Before EVERY push run the local gates and require them green:
  - \`node scripts/local-rust-check.mjs\` → the line must end with \`hard=0\` (the heuristic count is a baseline, ignore it)
  - \`node scripts/check-logging-boundaries.mjs\` → clean
  - \`node scripts/check-frontend-guardrails.mjs\` → OK
  - \`node --test tests/api-v1-routes-contract.test.mjs\` → 4 pass (it checks that the route table, the docs and the smoke script agree)
  - \`node --test --test-concurrency=1 "tests/**/*.test.mjs"\` → 3 known failures are environmental (browser startup ESM graph, chat-surface-bounded, chat-surface-virtual-adapter); anything else failing is yours.
- Push: \`git push -u origin agent/<step>\`. A push whose head commit only touches docs/markdown starts no CI run; if that happens, make the next push include a code change or run \`gh workflow run ci.yml --ref agent/<step>\`.
- CI on your branch runs clippy on the whole workspace plus every test. A run takes about 3–5 minutes. Find it: \`gh run list --branch agent/<step> --workflow CI --limit 1 --json databaseId,status,conclusion --jq '.[0]'\`. Poll with \`sleep 40\` between checks (use a loop with a bound, e.g. 20 iterations). Read errors: \`node scripts/local-rust-tools/ci-errors.mjs <run-id> "rust"\`. For the full test output: \`gh run view <run-id> --log --job <job-id> > /tmp-run.log\` is not available (no /tmp) — write to \`$HOME/.tmp-esl/run-<id>.log\` instead (\`mkdir -p $HOME/.tmp-esl\` first), then grep for \`FAILED\`, \`panicked at\`, \`left:\`, \`right:\`.
- When a test fails, first ask whether the CODE or the EXPECTATION is wrong, and settle it by reading the legacy JavaScript the behaviour comes from. Do not guess. In the previous steps roughly half the failing expectations were wrong and half were real bugs.
- Iterate until your branch's CI is green. Aim for few rounds by reading your code once more before each push (borrowing, types, imports, clippy lints).
- When done: leave the branch pushed, do NOT merge it into dev, do NOT delete it.

## API conventions (the /api/v1 facade)
- snake_case JSON; errors are \`{"error":{"code":"message"}}\` built with \`ApiError\` (\`crates/rusttavern/src/server/api/error.rs\`); \`503 backend_unavailable\` while the backend starts (\`app_state(&server).await?\`); write requests and stream subscriptions need the \`x-tt-invoke\` header (the CSRF rule already covers \`/api/v1\`).
- Routes are registered in \`crates/rusttavern/src/server/api/mod.rs\` in \`routes()\`, and the same list exists as \`DATA_ROUTES\` in that file's tests (its array length is in the type — update it). Every data route must also appear in \`docs/api/v1.md\` and be exercised in \`scripts/api-v1-smoke.mjs\`; the contract test enforces all three.
- A chat is addressed by the common scope fields \`character\`, \`chat\`, \`user_name\`, \`preset\` (\`ChatScope\` in \`server/api/regex.rs\`); \`resolve(&state, &scope)\` loads the card, the chat, the regex scripts and one shared macro environment for the request — reuse it.
- Application services live in \`crates/tt-application/src/services/\` and are wired in \`crates/rusttavern/src/app/composition/services/mod.rs\` (field on the \`Services\` struct in \`crates/rusttavern/src/app/state.rs\`); repository ports in \`crates/tt-ports/src/repositories/\`; adapters in \`crates/tt-adapter-*\`.

## Shared files — keep your edits small and additive
Three workers edit the same repository at the same time on three branches; an integrator merges them afterwards. These files are shared: \`crates/rusttavern/src/server/api/mod.rs\` (one route line + one DATA_ROUTES line each), \`docs/api/v1.md\` (one table row + one section each), \`scripts/api-v1-smoke.mjs\` (one block each), \`crates/tt-application/src/services/mod.rs\` (one \`pub mod\` line), \`crates/tt-ports/src/lib.rs\`, \`crates/rusttavern/src/app/state.rs\` and \`app/composition/services/mod.rs\` (one field each), workspace and crate \`Cargo.toml\`. Add lines; do not reorder, reformat or reword existing lines. Report every shared-file edit in your result.

## Step F, which G builds on
Prompt assembly exists: \`crates/tt-application/src/services/prompt_assembly/\` (\`settings.rs\`, \`collection.rs\`, \`budget.rs\`, \`build.rs\`), the endpoint \`POST /api/v1/prompt/assemble\` in \`crates/rusttavern/src/server/api/prompt.rs\` with the reusable \`assemble_for(state, &AssembleBody)\`, and \`activation(...)\` in \`server/api/worldinfo_activation.rs\` for the world info scan. The token counter \`ModelTokenCounter\` in \`prompt.rs\` uses \`state.services.tokenization_service\` (the Claude tokenizer) and falls back to a character estimate. Rendering a message to HTML: \`state.services.message_renderer\` (\`services/message_renderer/\`). Regex: \`state.services.regex_service\`. Macros: the \`MacroExpander\` trait in \`services/regex_service/engine.rs\`, implemented by \`SharedMacros\` (\`services/macro_service/\`).

## What to return
Your final answer is the structured result (the schema). Be exact: the integrator will merge from your \`branch\` and read \`notes_for_integrator\`. If you could not reach green, say so in \`green: false\` and describe the remaining error precisely.
`

const STEP_H = `
## Your step: H — the first slash commands
Scope (plan §4 and §11.2 H): the first batch of slash commands, landing in \`tt-application\`. The batch, by purpose: visibility \`/hide\` \`/unhide\` \`/pin\` \`/unpin\`; editing \`/del\` \`/add\` \`/inject\`; sending / generating \`/send\` \`/sendas\` \`/sys\` \`/impersonate\` \`/trigger\` \`/abort\`; flow \`/if\` \`/echo\`; variables \`/setvar\` \`/getvar\` \`/setglobalvar\` \`/getglobalvar\`. Semantics (plan §4): commands embedded in a card's message text are executed ONCE by the backend when that message lands (the legacy per-message whitelist of commands — read it in the legacy code); commands typed in the input box are executed by the backend too. The side effects (hide, pin, delete, add) land on the message data; the display layer only reads the result.

Spec: \`src/scripts/slash-commands.js\` (7000+ lines for 200+ commands — read ONLY the commands in the batch, plus \`executeSlashCommands\` / the parser at the top: how arguments are split, quoted, how \`|\` pipes and named arguments like \`id=3\` \`mode=foo\` work, what the return value looks like), and \`src/scripts/messages.js\` for \`/hide\` \`/unhide\` \`/pin\` effects on \`is_system\` / \`extra\`. Where a command's legacy behaviour needs JavaScript evaluation (\`/if\` comparisons), implement the comparison operators without eval; document the subset.

What exists: \`crates/tt-application/src/services/chat_service.rs\` (message add/update/delete?), \`chat_history_coordinator\`, \`quick_reply_service\` (check what it does with commands), the DTOs in \`crates/tt-application/src/dto/chat_dto.rs\` (\`is_system\`, \`is_user\`, \`extra\`), the macro engine (\`tt-domain/src/macros/\`, \`services/macro_service/\`) for \`/setvar\` & friends — these must use the SAME variable store the macros read (\`chat_metadata.variables\` for local, settings for global) through the shared macro environment of the request; step D left persistence to step G, so for the variable commands define what you need (a write through \`SharedMacros\` / \`Variables\` then saved) and if the persistence hook does not exist yet, implement the save via the existing chat repository's whole-file save or the metadata patch method, and tell the integrator in \`notes_for_integrator\`.

Generation-related commands (\`/trigger\` sends the text and generates; \`/impersonate\`; \`/abort\`; \`/send\` with the generate flag; \`/sendas\`, \`/sys\` add messages without generating) must not depend on step G's code existing: define a small async trait \`GenerationControl\` in \`crates/tt-ports/src/generation_control.rs\` (\`pub use\` it from \`tt-ports/src/lib.rs\`): for example \`async fn start(&self, request: GenerationRequest) -> Result<String, DomainError>\` (returns a generation id) and \`async fn abort(&self, id: &str) -> Result<(), DomainError>\`, with a plain \`GenerationRequest\` struct (the scope fields, the generation type, the text to send first). Your \`SlashCommandService\` takes \`Arc<dyn GenerationControl>\`; ship a \`NoGeneration\` implementation that returns a clear error ("generation is not wired yet") so everything compiles and tests today. The integrator will plug step G's service in.

Endpoint: \`POST /api/v1/slash/execute\` with the scope fields plus \`command\` (the text as typed, e.g. \`"/hide id=2"\`) or \`name\` + \`args\`; returns the command's result (the legacy \`SlashCommandResult\` shape: pipe text, isNarrator, etc. — keep what is meaningful) and a list of effects it applied (which message changed and how). Also a \`POST /api/v1/slash/parse\` (or fold into execute with \`dry_run: true\`) that returns how a command line is split, for the UI. Expose the batch's names, argument specs and one-line help in a \`GET /api/v1/slash/commands\`.

Tests: the parser (quoting, pipes, named args, macros in arguments), each non-generation command's effect on messages (fake repository), the per-message whitelist (a card message containing \`/hide\` executes on landing; one containing \`/del\` does not — match the legacy whitelist), the variable commands through the shared environment, and the contract test.

Own these files: \`services/slash_command/\` (new), \`server/api/slash.rs\` (new), \`tt-ports/src/generation_control.rs\` (new), the composition wiring for your service, and your lines in the shared files. Do not edit \`server/api/stream.rs\`, \`server/api/prompt.rs\`, \`server/api/generation.rs\`, \`services/generation/\` or \`services/prompt_assembly/\` — step G owns them.
`


phase('Build')
const result = await agent(`${COMMON}
${STEP_H}

Your step key is "h": your branch is agent/h.`, { label: 'build:h', phase: 'Build', agentType: 'general-purpose', schema: BUILD_RESULT, model: 'zai-coding-cn/glm-5.4', effort: 'max' })
return { built: result ? [{ ...result, key: 'h' }] : [] }
