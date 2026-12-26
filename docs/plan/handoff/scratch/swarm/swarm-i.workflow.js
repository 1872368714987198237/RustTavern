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

const STEP_I = `
## Your step: I — the ignored tests, the ts-rs export, the cleanup
Three things, in this order.

1. The ignored tests. There are six \`#[ignore\` attributes in the workspace (find them with \`grep -rn '#\\[ignore' crates\`): \`file_chat_repository::tests::non_c2_mutation_fails_closed_and_group_uses_the_same_guard\` (crates/tt-adapter-storage-core/src/repositories/file_chat_repository/tests.rs), \`file_character_repository::tests::shallow_index_returns_stale_cache_when_refresh_partially_fails\` and \`...shallow_index_signature_tracks_chat_stats_changes\` (crates/tt-adapter-storage-userdata/src/repositories/file_character_repository/tests.rs), \`miktik_tokenizer_repository::tests::cumulative_prefix_estimates_track_boundary_corpus\` (crates/tt-adapter-tokenization/src/miktik_tokenizer_repository.rs), \`settings_service::tests::sillytavern_settings_aggregate_uses_cache_until_signature_changes\` (crates/tt-application/src/services/settings_service.rs), and one in \`services/character_service/card_contract.rs\` whose note says the code under test was scheduled for deletion — check whether that code still exists; if it is gone, delete the test; if it stays, triage it like the others. For each: read the test and the code, decide whether the test is stale (the behaviour changed on purpose during the Phase 1 rewrite — read \`docs/plan/rewrite.md\` §1.2 and §8.1 for what changed) or the code is wrong (a real defect), then fix one side, remove the \`#[ignore\`, and push. The test now runs in CI, so it must pass there. Note: step G will add a method to the chat repository; do not restructure that file beyond the test — the integrator merges both.

2. ts-rs export (plan: "前端类型由 Rust 导出（ts-rs），不手写 DTO", target \`web/src/generated/\` for Phase 3). Add \`ts-rs\` as a workspace dependency (check crates.io docs via the source you have — you have no network for docs? you do have network: use \`curl -s https://crates.io/api/v1/crates/ts-rs\` to get the latest version, or check \`Cargo.lock\` of upstream ST forks — otherwise pick a conservative recent major, e.g. 10 or 11, and make sure the features you use exist in that major by reading \`~/.cargo\`? there is no cargo on this phone; rely on the crate's README via \`curl -s https://raw.githubusercontent.com/Aleph-Alpha/ts-rs/main/README.md\`). Derive \`TS\` on the response and request types the \`/api/v1\` facade uses: the DTOs in \`crates/tt-application/src/dto/\` that the facade returns (character, chat, preset, persona, settings summary...) and the facade's own types in \`crates/rusttavern/src/server/api/*.rs\` that are serialized (regex, render, macros, variables, worldinfo, prompt). Use \`#[ts(export)\`-\`export_to\`-\`...\` so that a \`cargo test export_bindings\` writes \`web/src/generated/<Type>.ts\`; add a CI step in \`.github/workflows/ci.yml\` that runs the export and commits the generated files back to the branch when they changed (use a git commit step with \`git config user.name/email\` set to the existing repo identity or a bot name, and a token with contents:write — check what the workflows already use: \`grep -rn "GITHUB_TOKEN\\|permissions:" .github/workflows\`; if the CI token lacks write permission, make the step upload the generated files as a build artifact and verify in CI that the committed ones are up to date instead — and say so). Do not try to cover step G's and H's new types (they do not exist yet); document in \`docs/api/v1.md\` how to add a type to the export. Watch for: \`#[ts(flatten)]\` vs \`#[serde(flatten)]\`, \`Option\` fields with \`skip_serializing_if\`, enum tagging attributes, \`serde_json::Value\` fields (ts-rs needs \`#[ts(type = "unknown")]\` or similar), and \`BTreeMap\`/\`HashMap\` keys. ts-rs generates one file per type; that is expected.

3. Cleanup: \`node scripts/local-rust-tools/prune-deps.mjs\` (reports unused cargo dependencies, conservative); act on its report only where you are sure (a crate's Cargo.toml entry that nothing in that crate uses). Do not change \`Cargo.lock\` by hand; the CI build updates it (a changed Cargo.lock will be part of your diff if a dependency is removed — that is fine, commit what CI... no: you cannot run cargo, so removing a dependency leaves Cargo.lock stale; CI will update it and fail if the lock is committed with \`--locked\`? check what \`ci.yml\` runs: if it uses \`--locked\`, do not remove dependencies — just report them).

Tests: every test you un-ignore must be green in CI on your branch. Also keep the contract test and the other gates green. Own these files: the test files above, \`Cargo.toml\` (workspace) and the \`Cargo.toml\` of crates that gain the ts-rs dependency, the DTO files (only adding derives and \`#[ts(...)]\` attributes — one line per struct/field, no reformatting), \`.github/workflows/ci.yml\`, \`web/src/generated/\`. Do not edit \`server/api/mod.rs\` route tables (you add no routes), \`server/api/stream.rs\`, \`server/api/prompt.rs\`, \`services/generation/\`, \`services/slash_command/\`.
`


phase('Build')
const result = await agent(`${COMMON}
${STEP_I}

Your step key is "i": your branch is agent/i.`, { label: 'build:i', phase: 'Build', agentType: 'general-purpose', schema: BUILD_RESULT, model: 'zai-coding-cn/glm-5.4', effort: 'max' })
return { built: result ? [{ ...result, key: 'i' }] : [] }
