# local-rust-tools

Helpers for changing Rust code on a machine without cargo. They operate on the
source tree directly; `node scripts/local-rust-check.mjs` is the gate afterwards.
None of them knows types: read the blind spots in `docs/plan/rewrite.md` §10.3.

| Script | Purpose |
| --- | --- |
| `rm-feature.mjs <name,…>` | `git rm` every `<name>.rs` / `<name>/` under `crates/*/src`, then drop the matching `mod <name>;` lines (with attached attributes/docs) |
| `rm-items.mjs <file> <name,…>` | remove items by name at any depth (methods, tests, `impl X` blocks, attached docs), plus `use` lines that name them |
| `rm-tests-using.mjs <file> <name,…>` | remove the `#[test]` functions whose body mentions any of the names |
| `restore-items.mjs <old> <current> <names> <anchor line>` | copy items by name from an old version of a file (`git show <rev>:<path> > old`) back in front of an anchor line |
| `registry-prune.mjs` | drop `register!` lines from `presentation/commands/registry.rs` whose command module file no longer exists |
| `outline.mjs <file> [regex] [--depth N]` | line ranges of items in a Rust file |
| `unused-non-test.mjs <file>…` | imports a file only uses inside `#[cfg(test)]` (trait imports show up as false positives) |
| `deadpub.mjs <crate src dir> <other dirs that may reference>…` | `pub` items nothing outside tests references; pass every crate that could reference them |
| `prune-deps.mjs` | remove `[dependencies]` entries no source file (tests included) mentions |
| `dangling.mjs` | names declared only in files deleted since `HEAD` that still appear in the tree; needs `DELETED_NAMES=<file>` |
| `ci-errors.mjs <run-id> [job filter]` | readable error blocks of a failed Actions run |

Typical loop for one deletion group:

```sh
node scripts/local-rust-tools/rm-feature.mjs a,b,c
node scripts/local-rust-tools/registry-prune.mjs
node scripts/local-rust-check.mjs --fix-uses --deleted a,b,c,DeletedTypeName
node scripts/local-rust-check.mjs            # must end with hard=0
```

tree-sitter is loaded from `~/.cache/rusttavern-tools` (installed on first use by
`local-rust-check.mjs`; pure WebAssembly).
