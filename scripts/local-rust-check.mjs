#!/usr/bin/env node
// Static checks for the Rust workspace that need no cargo toolchain.
//
// The dev machine for this project is a Termux phone without Rust installed:
// nothing is compiled locally and every build happens on GitHub Actions. That
// only works if the local loop can still catch the mistakes a compiler would,
// so this script parses every crate with tree-sitter and checks what can be
// checked without type information:
//
//   syntax        every file parses without ERROR / MISSING nodes
//   module tree   every `mod x;` has a file; every file is reachable from the
//                 crate root (unreachable files are silently ignored by rustc
//                 and rot)
//   paths         every `use` path and every inline `crate::` / `super::` /
//                 `self::` / `<workspace-crate>::` path resolves to an existing
//                 module or item; the first segment of a `use` is a known crate
//   registry      every `register!(registry, super::module::fn, …)` in the host
//                 points at an existing function with exactly those parameter
//                 names (the macro matches them by identifier)
//   workspace     Cargo.toml members and path dependencies exist; nothing
//                 depends on a crate that is gone; the boundary script's crate
//                 list matches the crates on disk
//   unused imports, dead private items   heuristics for the two warnings
//                 `-D warnings` turns into errors after a deletion
//   clippy-style   style lints that a line scan can see (the ones that have
//                 cost CI rounds: needless returns, items after the test
//                 module, `&'static` on consts, snake/camel case, …). Calibrated
//                 on a clippy-clean tree, so it is a hard check; a false
//                 positive gets a trailing `// style: allow` on its line
//
// Usage: node scripts/local-rust-check.mjs [--quiet-heuristics] [--only <check>] [--trace <text>]
//        node scripts/local-rust-check.mjs --fix-uses --deleted name1,name2
//
// --fix-uses removes the `use` leaves that broke because a listed name was
// deleted (single-leaf statements are deleted, list statements rebuilt), then
// exits so the next run can show what is left. Nothing else is rewritten.
// Exit code 1 when any hard check fails. Heuristic findings are listed last and
// always exit 1 as well: they need a decision, either the fix or a `#[allow]`.
//
// tree-sitter is loaded from the repository's node_modules when present, else
// from ~/.cache/rusttavern-tools (installed on first run with npm; the two
// packages are pure WebAssembly, nothing is compiled).
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const CRATES_ROOT = path.join(REPO_ROOT, 'crates');
const TOOL_DIR = path.join(os.homedir(), '.cache', 'rusttavern-tools');
const BUILTIN_CRATES = new Set(['std', 'core', 'alloc', 'proc_macro', 'test', 'self', 'crate', 'super']);
const HARD_CHECKS = ['syntax', 'module', 'path', 'registry', 'workspace', 'clippy-style'];
const HEURISTIC_CHECKS = ['unused-import', 'dead-code'];

const argv = process.argv.slice(2);
const quietHeuristics = argv.includes('--quiet-heuristics');
const onlyIndex = argv.indexOf('--only');
const only = onlyIndex === -1 ? null : argv[onlyIndex + 1];
const traceIndex = argv.indexOf('--trace');
const TRACE = traceIndex === -1 ? null : argv[traceIndex + 1];
const fixUses = argv.includes('--fix-uses');
const deletedIndex = argv.indexOf('--deleted');
const DELETED = new Set(deletedIndex === -1 ? [] : argv[deletedIndex + 1].split(',').map((name) => name.trim()).filter(Boolean));
function trace(message) {
    if (TRACE && message.includes(TRACE)) {
        console.log('[trace]', message);
    }
}

// ---------------------------------------------------------------------------
// tree-sitter provisioning
// ---------------------------------------------------------------------------
async function loadTreeSitter() {
    const candidates = [];
    try {
        candidates.push({ require: createRequire(path.join(REPO_ROOT, 'package.json')) });
    } catch {
        // no repository package.json; fall through to the tool dir
    }
    candidates.push({ require: createRequire(path.join(TOOL_DIR, 'package.json')) });
    for (const candidate of candidates) {
        try {
            const entry = candidate.require.resolve('web-tree-sitter');
            const module = await import(pathToFileURL(entry).href);
            const Parser = module.Parser ?? module.default?.Parser;
            const Language = module.Language ?? module.default?.Language;
            if (Parser && Language) {
                // The grammar ships in a sibling package; search the node_modules root.
                const wasm = findGrammarWasm(path.dirname(path.dirname(entry)));
                if (wasm) {
                    return { Parser, Language, wasm };
                }
            }
        } catch {
            // try the next location
        }
    }
    console.log('[local-rust-check] installing tree-sitter (WebAssembly) into', TOOL_DIR);
    fs.mkdirSync(TOOL_DIR, { recursive: true });
    execFileSync(
        'npm',
        [
            'install',
            '--prefix',
            TOOL_DIR,
            '--no-audit',
            '--no-fund',
            '--silent',
            'web-tree-sitter@0.25',
            'tree-sitter-wasms@0.1',
        ],
        { stdio: 'inherit' },
    );
    const require = createRequire(path.join(TOOL_DIR, 'package.json'));
    const module = await import(pathToFileURL(require.resolve('web-tree-sitter')).href);
    const wasm = findGrammarWasm(path.join(TOOL_DIR, 'node_modules'));
    return {
        Parser: module.Parser ?? module.default?.Parser,
        Language: module.Language ?? module.default?.Language,
        wasm,
    };
}

function findGrammarWasm(root) {
    let found = null;
    function walk(dir, depth) {
        if (found || depth > 6) {
            return;
        }
        let entries;
        try {
            entries = fs.readdirSync(dir, { withFileTypes: true });
        } catch {
            return;
        }
        for (const entry of entries) {
            const full = path.join(dir, entry.name);
            if (entry.isDirectory()) {
                walk(full, depth + 1);
            } else if (entry.name === 'tree-sitter-rust.wasm') {
                found = full;
                return;
            }
        }
    }
    walk(root, 0);
    return found;
}

// ---------------------------------------------------------------------------
// model
// ---------------------------------------------------------------------------
class Crate {
    constructor(packageName, dir) {
        this.packageName = packageName;
        this.dir = dir;
        this.libName = packageName.replace(/-/g, '_');
        this.dependencies = new Set();
        this.files = new Map(); // absolute path -> { text, tree, lines, modulePath }
        this.modules = new Map(); // module path (string) -> { file, items: Map<name, {kind, target?, glob?}> }
        this.macros = new Set(); // macro_rules! names, reachable at the crate root through #[macro_use]
    }
}

const findings = [];
function report(check, location, message) {
    findings.push({ check, location, message });
}

function walkRsFiles(dir, out) {
    let entries;
    try {
        entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
        return out;
    }
    for (const entry of entries) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) {
            walkRsFiles(full, out);
        } else if (entry.name.endsWith('.rs')) {
            out.push(full);
        }
    }
    return out;
}

// A deliberately small Cargo.toml reader: section headers plus `name = value`
// lines. Dependency tables inline (`foo = { path = "…" }`) and workspace
// inheritance (`foo = { workspace = true }`) are the only shapes this repo uses.
function readCargoManifest(file) {
    const text = fs.readFileSync(file, 'utf8');
    const manifest = { package: null, lib: null, sections: new Map() };
    let section = null;
    const logicalLines = [];
    // Join multi-line values (`members = [\n    "crates/x",\n]`) into one line.
    let pending = '';
    for (const rawLine of text.split('\n')) {
        const line = rawLine.trim();
        if (pending) {
            pending += ` ${line}`;
            if (balanced(pending)) {
                logicalLines.push(pending);
                pending = '';
            }
            continue;
        }
        if (/^#/.test(line) || line === '') {
            continue;
        }
        if (/^[A-Za-z0-9_-]+\s*=\s*\[/.test(line) && !balanced(line)) {
            pending = line;
            continue;
        }
        logicalLines.push(line);
    }
    for (const line of logicalLines) {
        const header = /^\[([^\]]+)\]$/.exec(line);
        if (header) {
            section = header[1];
            if (!manifest.sections.has(section)) {
                manifest.sections.set(section, []);
            }
            continue;
        }
        if (/^\[\[/.test(line)) {
            section = null;
        }
        const pair = /^([A-Za-z0-9_-]+)\s*=\s*(.*)$/.exec(line);
        if (pair && section) {
            manifest.sections.get(section).push({ key: pair[1], value: pair[2] });
            if (section === 'package' && pair[1] === 'name') {
                manifest.package = pair[2].replace(/"/g, '');
            }
            if (section === 'lib' && pair[1] === 'name') {
                manifest.lib = pair[2].replace(/"/g, '');
            }
        }
    }
    return manifest;
}

// Brackets and braces outside strings are balanced.
function balanced(text) {
    let depth = 0;
    let inString = false;
    for (let index = 0; index < text.length; index += 1) {
        const char = text[index];
        if (char === '"' && text[index - 1] !== '\\') {
            inString = !inString;
        } else if (!inString && (char === '[' || char === '{')) {
            depth += 1;
        } else if (!inString && (char === ']' || char === '}')) {
            depth -= 1;
        }
    }
    return depth <= 0;
}

function parseStringArray(value) {
    return [...value.matchAll(/"([^"]+)"/g)].map((match) => match[1]);
}

function readWorkspace() {
    const manifest = readCargoManifest(path.join(REPO_ROOT, 'Cargo.toml'));
    const workspace = manifest.sections.get('workspace.dependencies') ?? [];
    const memberEntry = (manifest.sections.get('workspace') ?? []).find((entry) => entry.key === 'members');
    const members = memberEntry ? parseStringArray(memberEntry.value) : [];
    return { members, workspaceDependencies: new Set(workspace.map((entry) => entry.key)) };
}

function loadCrates(workspace) {
    const crates = new Map();
    for (const member of workspace.members) {
        const dir = path.join(REPO_ROOT, member);
        const file = path.join(dir, 'Cargo.toml');
        if (!fs.existsSync(file)) {
            report('workspace', path.relative(REPO_ROOT, file), 'workspace member has no Cargo.toml');
            continue;
        }
        const manifest = readCargoManifest(file);
        const packageName = manifest.package ?? path.basename(dir);
        const crate = new Crate(packageName, dir);
        if (manifest.lib) {
            crate.libName = manifest.lib;
        }
        for (const section of ['dependencies', 'dev-dependencies', 'build-dependencies']) {
            for (const entry of manifest.sections.get(section) ?? []) {
                const rename = /\bpackage\s*=\s*"([^"]+)"/.exec(entry.value);
                // The key is the name the source code uses; `package =` is the crate's real name.
                crate.dependencies.add(entry.key.replace(/-/g, '_'));
                if (rename) {
                    crate.dependencies.add(rename[1].replace(/-/g, '_'));
                }
            }
        }
        crates.set(packageName, crate);
    }
    // A directory under crates/ that the workspace does not list is either a
    // leftover or a member list that was not updated.
    for (const entry of fs.readdirSync(CRATES_ROOT, { withFileTypes: true })) {
        if (!entry.isDirectory()) {
            continue;
        }
        const listed = [...crates.values()].some((crate) => path.resolve(crate.dir) === path.join(CRATES_ROOT, entry.name));
        if (!listed) {
            report('workspace', `crates/${entry.name}`, 'directory exists but is not a workspace member');
        }
    }
    return crates;
}

// ---------------------------------------------------------------------------
// module tree
// ---------------------------------------------------------------------------
const ITEM_KINDS = new Map([
    ['function_item', 'fn'],
    ['struct_item', 'struct'],
    ['enum_item', 'enum'],
    ['union_item', 'union'],
    ['trait_item', 'trait'],
    ['type_item', 'type'],
    ['const_item', 'const'],
    ['static_item', 'static'],
    ['macro_definition', 'macro'],
    ['extern_crate_declaration', 'extern crate'],
]);

class Analyzer {
    constructor(parser, crates) {
        this.parser = parser;
        this.crates = crates;
        this.reached = new Map(); // crate -> Set(files)
    }

    async analyzeAll() {
        for (const crate of this.crates.values()) {
            this.reached.set(crate, new Set());
            const srcDir = path.join(crate.dir, 'src');
            const rootName = fs.existsSync(path.join(srcDir, 'lib.rs')) ? 'lib.rs' : 'main.rs';
            const all = walkRsFiles(srcDir, []);
            for (const file of all) {
                this.parseFile(crate, file);
            }
            if (fs.existsSync(path.join(srcDir, rootName))) {
                this.visitModule(crate, path.join(srcDir, rootName), '', true);
            } else {
                report('module', path.relative(REPO_ROOT, srcDir), 'no lib.rs or main.rs');
            }
            if (rootName === 'lib.rs' && all.includes(path.join(srcDir, 'main.rs'))) {
                // The binary crate root beside the library root.
                this.reached.get(crate).add(path.join(srcDir, 'main.rs'));
            }
            for (const file of all) {
                if (!this.reached.get(crate).has(file)) {
                    report(
                        'module',
                        path.relative(REPO_ROOT, file),
                        'file is not reachable from the crate root through `mod` declarations',
                    );
                }
            }
            for (const name of ['build.rs']) {
                const file = path.join(crate.dir, name);
                if (fs.existsSync(file)) {
                    this.parseFile(crate, file);
                }
            }
            for (const file of walkRsFiles(path.join(crate.dir, 'tests'), [])) {
                this.parseFile(crate, file);
            }
        }
    }

    parseFile(crate, file) {
        if (crate.files.has(file)) {
            return crate.files.get(file);
        }
        const text = fs.readFileSync(file, 'utf8');
        const tree = this.parser.parse(text);
        const info = { text, tree, lines: null, modulePath: null, crate };
        crate.files.set(file, info);
        this.checkSyntax(crate, file, info);
        return info;
    }

    checkSyntax(crate, file, info) {
        if (!info.tree.rootNode.hasError) {
            return;
        }
        const cursor = info.tree.rootNode.walk();
        let reported = 0;
        const visit = (node) => {
            if (node.type === 'ERROR' || node.isMissing) {
                if (reported < 5) {
                    report(
                        'syntax',
                        `${path.relative(REPO_ROOT, file)}:${node.startPosition.row + 1}`,
                        node.isMissing ? `missing ${node.type}` : `syntax error near \`${node.text.slice(0, 60).replace(/\s+/g, ' ')}\``,
                    );
                }
                reported += 1;
                return;
            }
            for (let index = 0; index < node.namedChildCount; index += 1) {
                visit(node.namedChild(index));
            }
        };
        visit(info.tree.rootNode);
    }

    // Directory in which the children of module `modPath` (declared in `file`) live.
    childDir(modPath, file) {
        const base = path.basename(file);
        if (modPath === '') {
            return path.dirname(file);
        }
        return base === 'mod.rs' || base === 'lib.rs' || base === 'main.rs'
            ? path.dirname(file)
            : path.join(path.dirname(file), base.slice(0, -3));
    }

    resolveModuleFile(modPath, name, file) {
        const dir = this.childDir(modPath, file);
        const asFile = path.join(dir, `${name}.rs`);
        const asDir = path.join(dir, name, 'mod.rs');
        if (fs.existsSync(asFile)) {
            return asFile;
        }
        if (fs.existsSync(asDir)) {
            return asDir;
        }
        return null;
    }

    moduleInfo(crate, modPath, file) {
        let info = crate.modules.get(modPath);
        if (!info) {
            info = { file, items: new Map() };
            crate.modules.set(modPath, info);
        }
        return info;
    }

    visitModule(crate, file, modPath) {
        const reached = this.reached.get(crate);
        if (reached.has(file)) {
            return;
        }
        reached.add(file);
        const info = this.parseFile(crate, file);
        info.modulePath = modPath;
        const module = this.moduleInfo(crate, modPath, file);
        this.collectItems(crate, info.tree.rootNode, modPath, module);
    }

    collectItems(crate, container, modPath, module) {
        for (const node of namedChildren(container)) {
            if (node.type === 'mod_item') {
                const name = node.childForFieldName('name')?.text;
                if (name) {
                    // Child modules are resolvable as items of their parent.
                    if (!module.items.has(name)) {
                        module.items.set(name, { kind: 'module', node });
                    }
                }
                if (node.childForFieldName('body')) {
                    const inlinePath = joinModule(modPath, name);
                    const inline = this.moduleInfo(crate, inlinePath, module.file);
                    this.collectItems(crate, node.childForFieldName('body'), inlinePath, inline);
                }
                continue;
            }
            const kind = ITEM_KINDS.get(node.type);
            if (kind) {
                const name = node.childForFieldName('name')?.text;
                if (name) {
                    module.items.set(name, { kind, node });
                    if (kind === 'macro') {
                        crate.macros.add(name);
                    }
                }
                continue;
            }
            if (node.type === 'use_declaration') {
                for (const leaf of collectUseLeaves(node)) {
                    if (leaf.glob) {
                        module.items.set('*', { kind: 'glob', target: leaf.segments });
                        continue;
                    }
                    const localName = leaf.alias ?? (leaf.segments.at(-1) === 'self' ? leaf.segments.at(-2) : leaf.segments.at(-1));
                    if (localName) {
                        // Keep the first binding, like rustc's duplicate-import error.
                        if (!module.items.has(localName)) {
                            module.items.set(localName, { kind: 'use', target: leaf.segments });
                        }
                    }
                }
            }
        }
        // External modules declared without a body.
        for (const node of namedChildren(container)) {
            if (node.type !== 'mod_item' || node.childForFieldName('body')) {
                continue;
            }
            const name = node.childForFieldName('name')?.text;
            if (!name) {
                continue;
            }
            const childFile = this.resolveModuleFile(modPath, name, module.file);
            const childPath = joinModule(modPath, name);
            if (!childFile) {
                report(
                    'module',
                    `${path.relative(REPO_ROOT, module.file)}:${node.startPosition.row + 1}`,
                    `\`mod ${name};\` has no ${name}.rs or ${name}/mod.rs`,
                );
                this.moduleInfo(crate, childPath, module.file);
                continue;
            }
            this.visitModule(crate, childFile, childPath);
        }
    }
}

function* namedChildren(node) {
    for (let index = 0; index < node.namedChildCount; index += 1) {
        yield node.namedChild(index);
    }
}

function joinModule(parent, name) {
    return parent === '' ? name : `${parent}::${name}`;
}

function splitModule(modPath) {
    return modPath === '' ? [] : modPath.split('::');
}

// Every imported name of a `use` declaration, with its full path.
function collectUseLeaves(node) {
    const argument = node.childForFieldName('argument');
    if (!argument) {
        return [];
    }
    const leaves = [];
    const walk = (current, prefix) => {
        if (!current) {
            return;
        }
        switch (current.type) {
            case 'identifier':
            case 'crate':
            case 'self':
            case 'super': {
                leaves.push({ segments: [...prefix, current.text] });
                return;
            }
            case 'scoped_identifier': {
                const head = collectSegments(current.path ?? current.childForFieldName('path'));
                const tail = current.childForFieldName('name')?.text;
                if (tail !== undefined) {
                    leaves.push({ segments: [...prefix, ...head, tail] });
                }
                return;
            }
            case 'use_wildcard': {
                // The path is an unnamed child here, not a `path` field.
                const head = collectSegments(current.childForFieldName('path') ?? current.namedChild(0));
                leaves.push({ segments: [...prefix, ...head], glob: true });
                return;
            }
            case 'use_list': {
                for (const child of namedChildren(current)) {
                    walk(child, prefix);
                }
                return;
            }
            case 'scoped_use_list': {
                const head = collectSegments(current.path ?? current.childForFieldName('path'));
                for (const child of namedChildren(current.list ?? current.childForFieldName('list'))) {
                    walk(child, [...prefix, ...head]);
                }
                return;
            }
            case 'use_as_clause': {
                const head = collectSegments(current.argument ?? current.childForFieldName('argument'));
                const alias = (current.alias ?? current.childForFieldName('alias'))?.text;
                leaves.push({ segments: [...prefix, ...head], alias });
                return;
            }
            default: {
                // Nested paths inside a use list arrive as scoped_identifier / identifier.
                const segments = collectSegments(current);
                if (segments.length > 0) {
                    leaves.push({ segments: [...prefix, ...segments] });
                }
            }
        }
    };
    walk(argument, []);
    return leaves;
}

// Segments of a path expression, left to right.
function collectSegments(node) {
    if (!node) {
        return [];
    }
    if (node.type === 'identifier') {
        return [node.text];
    }
    if (node.type === 'scoped_identifier') {
        return [...collectSegments(node.path ?? node.childForFieldName('path')), node.childForFieldName('name')?.text ?? ''];
    }
    if (node.type === 'crate' || node.type === 'self' || node.type === 'super') {
        return [node.text];
    }
    return [];
}

// ---------------------------------------------------------------------------
// path resolution
// ---------------------------------------------------------------------------
class Resolver {
    constructor(crates) {
        this.crates = crates;
        this.crateByLibName = new Map([...crates.values()].map((crate) => [crate.libName, crate]));
    }

    // Resolve `segments` starting from `module` of `crate`. Returns
    // { ok, kind: 'module' | 'item' | 'external', crate?, module?, missing?, index? }.
    resolve(crate, modulePath, segments, depth = 0) {
        trace(`resolve ${crate.packageName} [${modulePath || '<root>'}] ${segments.join('::')} d=${depth}`);
        if (depth > 24) {
            return { ok: true, kind: 'external' };
        }
        if (segments.length === 0) {
            return { ok: true, kind: 'module', crate, module: modulePath };
        }
        let index = 0;
        let current = { crate, module: modulePath };
        let viaUse = false;
        while (index < segments.length && ['crate', '$crate', 'self', 'super'].includes(segments[index])) {
            const head = segments[index];
            if (head === 'crate' || head === '$crate') {
                current = { crate, module: '' };
            } else if (head === 'super') {
                const parts = splitModule(current.module);
                if (parts.length === 0) {
                    return { ok: false, missing: 'super', index, reason: '`super` at crate root' };
                }
                parts.pop();
                current.module = parts.join('::');
            }
            index += 1;
        }
        const rest = segments.slice(index);
        if (rest.length === 0) {
            return { ok: true, kind: 'module', crate: current.crate, module: current.module };
        }

        // First real segment: a workspace crate, another dependency, or a local name.
        const first = rest[0];
        const local = this.lookupLocal(current.crate, current.module, first, depth);
        if (local.ok) {
            return this.descend(local, rest, 1, depth);
        }
        if (crate.macros.has(first)) {
            return { ok: true, kind: 'macro' };
        }
        const targetCrate = this.crateByLibName.get(first);
        if (targetCrate) {
            if (!crate.dependencies.has(first) && crate.libName !== first) {
                return {
                    ok: false,
                    missing: first,
                    index,
                    reason: `${crate.packageName} does not depend on ${targetCrate.packageName}`,
                };
            }
            const sub = this.resolve(targetCrate, '', rest.slice(1), depth + 1);
            if (!sub.ok && sub.index !== undefined) {
                sub.index += index + 1;
            }
            return sub;
        }
        if (BUILTIN_CRATES.has(first) || crate.dependencies.has(first)) {
            return { ok: true, kind: 'external' };
        }
        if (viaUse) {
            return { ok: true, kind: 'external' };
        }
        return {
            ok: false,
            missing: first,
            index,
            reason: `unknown crate or unresolved name \`${first}\` in \`${current.module || '<root>'}\` of ${crate.packageName}`,
        };
    }

    // Find `name` in module `modulePath`: an item, a child module, or a `use`
    // binding (followed to its target).
    lookupLocal(crate, modulePath, name, depth = 0) {
        if (depth > 24) {
            return { ok: false };
        }
        const module = crate.modules.get(modulePath);
        trace(`lookup ${crate.packageName} [${modulePath || '<root>'}] ${name} module=${module ? 'yes' : 'MISSING'} items=${module ? module.items.size : 0} d=${depth}`);
        if (!module) {
            return { ok: false };
        }
        const item = module.items.get(name);
        if (item) {
            if (item.kind === 'use') {
                return { ok: true, kind: 'use', crate, target: item.target, from: modulePath };
            }
            if (item.kind === 'glob') {
                return { ok: false };
            }
            if (item.kind === 'module') {
                return { ok: true, kind: 'module', crate, module: joinModule(modulePath, name) };
            }
            return { ok: true, kind: item.kind === 'macro' ? 'macro' : 'item', itemType: item.kind };
        }
        // Glob re-exports: `pub use other::*`.
        for (const [key, value] of module.items) {
            if (key !== '*' || !value.target) {
                continue;
            }
            const target = this.resolve(crate, modulePath, value.target.filter((segment) => segment !== '*'), depth + 1);
            if (target.ok && target.kind === 'module') {
                const inner = this.lookupLocal(target.crate, target.module, name, depth + 1);
                if (inner.ok) {
                    return inner;
                }
            }
        }
        return { ok: false };
    }

    descend(first, segments, index, depth) {
        let state = first;
        let position = index;
        while (position < segments.length) {
            if (!state.ok) {
                return { ...state, index: position - 1 };
            }
            if (state.kind === 'external') {
                return state;
            }
            if (state.kind === 'use') {
                const target = this.resolve(state.crate ?? first.crate, state.from, state.target, depth + 1);
                state = target;
                continue;
            }
            if (state.kind === 'item' || state.kind === 'macro') {
                // `Enum::Variant`, `Trait::method`, `Type::ASSOC`: past an item
                // nothing can be checked without type information.
                return { ok: true, kind: 'item' };
            }
            if (state.kind === 'module') {
                const next = this.lookupLocal(state.crate, state.module, segments[position], depth + 1);
                if (!next.ok && state.crate.macros.has(segments[position])) {
                    // `#[macro_use]` puts macro_rules! macros in scope at the crate root.
                    return { ok: true, kind: 'macro' };
                }
                if (!next.ok) {
                    return {
                        ok: false,
                        missing: segments[position],
                        index: position,
                        reason: `\`${segments[position]}\` not found in \`${state.module || '<root>'}\` of ${state.crate.packageName}`,
                    };
                }
                state = next;
                position += 1;
                continue;
            }
            return { ok: false, missing: segments[position], index: position, reason: 'unexpected resolution state' };
        }
        if (!state.ok) {
            return state;
        }
        if (state.kind === 'use') {
            const target = this.resolve(state.crate, state.from, state.target, depth + 1);
            return target.ok ? { ok: true, kind: target.kind } : target;
        }
        return state;
    }
}

// ---------------------------------------------------------------------------
// checks
// ---------------------------------------------------------------------------
const brokenUses = [];

function checkPaths(analyzer, resolver) {
    for (const crate of analyzer.crates.values()) {
        for (const [file, info] of crate.files) {
            if (info.modulePath === null) {
                continue; // build.rs / integration tests: syntax only
            }
            const location = (node) => `${path.relative(REPO_ROOT, file)}:${node.startPosition.row + 1}`;
            const visit = (node, modPath) => {
                if (node.type === 'mod_item' && node.childForFieldName('body')) {
                    // Items inside an inline module resolve relative to it.
                    const inlineName = node.childForFieldName('name')?.text ?? '';
                    for (const child of namedChildren(node.childForFieldName('body'))) {
                        visit(child, joinModule(modPath, inlineName));
                    }
                    return;
                }
                if (node.type === 'use_declaration') {
                    const isPublic = hasVisibility(node, 'pub');
                    for (const leaf of collectUseLeaves(node)) {
                        const segments = leaf.segments.filter((segment) => segment !== '$crate');
                        if (segments.length === 0 || (segments.length === 1 && leaf.glob)) {
                            continue;
                        }
                        // `path::{self, X}` imports the module; drop the trailing `self`.
                        const effective = segments.at(-1) === 'self' || segments.at(-1) === 'Self' ? segments.slice(0, -1) : segments;
                        const shown = segments.join('::');
                        const result = resolver.resolve(crate, modPath, leaf.glob ? effective.slice(0, -1) : effective);
                        if (!result.ok && fixUses && leaf.segments.some((segment) => DELETED.has(segment))) {
                            brokenUses.push({ file, node, key: `${leaf.segments.join('::')} as ${leaf.alias ?? ''}` });
                            continue;
                        }
                        if (!result.ok && !isPublic) {
                            report('path', location(node), `use \`${shown}\`: ${result.reason ?? 'unresolved'}`);
                        } else if (!result.ok && isPublic) {
                            report('path', location(node), `pub use \`${shown}\`: ${result.reason ?? 'unresolved'}`);
                        } else if (result.ok && result.kind === 'external' && segments.length > 1) {
                            const head = segments[0];
                            if (analyzer.crates.size && BUILTIN_CRATES.has(head)) {
                                return;
                            }
                        }
                    }
                    return;
                }
                if (node.type === 'scoped_identifier') {
                    const parent = node.parent;
                    const insideUse = ancestorOfType(node, 'use_declaration');
                    const text = node.text;
                    const head = text.split('::')[0];
                    const interesting =
                        ['crate', '$crate', 'self', 'super'].includes(head) || resolver.crateByLibName.has(head);
                    if (!insideUse && interesting && !(parent?.type === 'scoped_identifier')) {
                        const segments = collectSegments(node).filter((segment) => segment !== '$crate' && segment !== '');
                        const isMacro = parent?.type === 'macro_invocation';
                        const path = isMacro ? segments.slice(0, -1) : segments;
                        const result = resolver.resolve(crate, modPath, path);
                        if (!result.ok) {
                            report('path', location(node), `\`${text}\`: ${result.reason ?? 'unresolved'}`);
                        }
                    }
                    return;
                }
                for (const child of namedChildren(node)) {
                    visit(child, modPath);
                }
            };
            visit(info.tree.rootNode, info.modulePath);
        }
    }
}

function hasVisibility(node, keyword) {
    for (const child of namedChildren(node)) {
        if (child.type === 'visibility_modifier') {
            return child.text.includes(keyword);
        }
        if (child.type !== 'attribute_item') {
            break;
        }
    }
    return false;
}

function ancestorOfType(node, type) {
    let current = node.parent;
    while (current) {
        if (current.type === type) {
            return current;
        }
        current = current.parent;
    }
    return null;
}

function checkRegistry(analyzer) {
    const host = [...analyzer.crates.values()].find((crate) => crate.packageName === 'rusttavern');
    if (!host) {
        return;
    }
    const registryFile = path.join(host.dir, 'src', 'presentation', 'commands', 'registry.rs');
    const info = host.files.get(registryFile);
    if (!info) {
        report('registry', path.relative(REPO_ROOT, registryFile), 'registry.rs not parsed');
        return;
    }
    const pattern = /register(?:_sync)?!\(\s*registry\s*,\s*super::(\w+)::(\w+)\s*(?:,\s*name:\s*"([^"]*)")?\s*(?:,\s*([^)]*))?\)/g;
    let count = 0;
    for (const match of info.text.matchAll(pattern)) {
        count += 1;
        const [, moduleName, functionName, explicitName, argText] = match;
        const commandFile = path.join(host.dir, 'src', 'presentation', 'commands', `${moduleName}.rs`);
        const commandInfo = host.files.get(commandFile);
        const line = info.text.slice(0, match.index).split('\n').length;
        if (!commandInfo) {
            report('registry', `${path.relative(REPO_ROOT, registryFile)}:${line}`, `\`super::${moduleName}\` has no parsed file`);
            continue;
        }
        const fn = findFunction(commandInfo.tree.rootNode, functionName);
        if (!fn) {
            report(
                'registry',
                `${path.relative(REPO_ROOT, registryFile)}:${line}`,
                `\`${moduleName}::${functionName}\` is registered but not defined in ${moduleName}.rs`,
            );
            continue;
        }
        // Macro forms: `state: a, b` (then the function also takes `state`),
        // `state:` alone, or a bare list without `state`.
        const tokens = argText ? argText.split(',').map((part) => part.trim()).filter(Boolean) : [];
        const args = [];
        let takesState = false;
        for (const token of tokens) {
            if (token.startsWith('state:')) {
                takesState = true;
                const first = token.slice('state:'.length).trim();
                if (first) {
                    args.push(first);
                }
            } else if (token === 'state') {
                takesState = true;
            } else {
                args.push(token);
            }
        }
        const parameters = fnParameters(fn);
        const expected = takesState ? [...args, 'state'] : args;
        // The macro passes arguments positionally, so only the arity must match;
        // a name difference is worth a look because the registered name is the
        // JSON key the frontend has to send.
        if (expected.length !== parameters.length) {
            report(
                'registry',
                `${path.relative(REPO_ROOT, registryFile)}:${line}`,
                `\`${functionName}\`: registered ${expected.length} argument(s) [${expected.join(', ')}] but the function takes ${parameters.length} [${parameters.join(', ')}]` +
                    (explicitName ? ` (name "${explicitName}")` : ''),
            );
        } else {
            const renamed = args.filter((name, position) => parameters[position] !== name && !parameters[position].startsWith('_'));
            if (renamed.length) {
                console.log(
                    `[registry-note] ${path.relative(REPO_ROOT, registryFile)}:${line} \`${functionName}\`: registered as [${args.join(', ')}], parameters are [${parameters.slice(0, args.length).join(', ')}]`,
                );
            }
        }
    }
    if (count === 0) {
        report('registry', path.relative(REPO_ROOT, registryFile), 'no register! calls recognised');
    }
    return count;
}

function findFunction(node, name) {
    for (const child of namedChildren(node)) {
        if ((child.type === 'function_item' || child.type === 'function_signature_item') && child.childForFieldName('name')?.text === name) {
            return child;
        }
    }
    return null;
}

function fnParameters(node) {
    const parameters = node.childForFieldName('parameters');
    if (!parameters) {
        return [];
    }
    const names = [];
    for (const child of namedChildren(parameters)) {
        if (child.type === 'self_parameter') {
            names.push('self');
        } else if (child.type === 'parameter' || child.type === 'function_parameter') {
            const pattern = child.childForFieldName('pattern');
            const text = (pattern ? pattern.text : child.text.split(':')[0]).replace(/^mut\s+/, '').trim();
            names.push(text.replace(/^\(|\)$/g, ''));
        }
    }
    return names;
}

function checkWorkspaceDependencies(crates, workspace) {
    for (const crate of crates.values()) {
        const manifest = readCargoManifest(path.join(crate.dir, 'Cargo.toml'));
        const relative = path.relative(REPO_ROOT, path.join(crate.dir, 'Cargo.toml'));
        const libNames = new Map([...crates.values()].map((other) => [other.packageName, other.libName]));
        for (const section of ['dependencies', 'dev-dependencies', 'build-dependencies']) {
            for (const entry of manifest.sections.get(section) ?? []) {
                const pathDep = /\bpath\s*=\s*"([^"]+)"/.exec(entry.value);
                if (pathDep) {
                    const target = path.resolve(crate.dir, pathDep[1]);
                    if (!fs.existsSync(path.join(target, 'Cargo.toml'))) {
                        report('workspace', relative, `${section}: path dependency "${pathDep[1]}" does not exist`);
                    } else {
                        const targetName = readCargoManifest(path.join(target, 'Cargo.toml')).package;
                        if (!targetName) {
                            report('workspace', relative, `${section}: "${pathDep[1]}" has no package name`);
                        }
                    }
                    continue;
                }
                if (/\bworkspace\s*=\s*true/.test(entry.value)) {
                    if (!workspace.workspaceDependencies.has(entry.key)) {
                        report('workspace', relative, `${section}: \`${entry.key} = { workspace = true }\` but the workspace does not declare it`);
                    }
                }
            }
        }
        // Dependencies written as bare crate names of removed workspace members.
        for (const entry of manifest.sections.get('dependencies') ?? []) {
            const known = [...libNames.values(), ...workspace.workspaceDependencies];
            if (!known.includes(entry.key.replace(/-/g, '_')) && !/version|path|workspace|features|optional|default-features|package/.test(entry.value)) {
                // A bare `name = true`-style entry never occurs here; ignore.
            }
        }
    }
    // The boundary guard lists crates by hand; keep it in step with the tree.
    const boundaryScript = path.join(REPO_ROOT, 'scripts', 'check-rust-crate-boundaries.mjs');
    if (fs.existsSync(boundaryScript)) {
        const text = fs.readFileSync(boundaryScript, 'utf8');
        const listed = new Set([...text.matchAll(/crateConfig\(\s*'([^']+)'/g)].map((match) => match[1]));
        for (const name of listed) {
            if (!crates.has(name) && name !== 'rusttavern') {
                report('workspace', 'scripts/check-rust-crate-boundaries.mjs', `lists crate \`${name}\`, which is not a workspace member`);
            }
        }
        for (const name of crates.keys()) {
            if (!listed.has(name) && name !== 'rusttavern') {
                report('workspace', 'scripts/check-rust-crate-boundaries.mjs', `does not list workspace member \`${name}\``);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// --fix-uses
// ---------------------------------------------------------------------------
function applyUseFixes() {
    const byFile = new Map();
    for (const entry of brokenUses) {
        if (!byFile.has(entry.file)) {
            byFile.set(entry.file, new Map());
        }
        const nodes = byFile.get(entry.file);
        if (!nodes.has(entry.node.id)) {
            nodes.set(entry.node.id, { node: entry.node, broken: new Set() });
        }
        nodes.get(entry.node.id).broken.add(entry.key);
    }
    let removedLeaves = 0;
    let removedStatements = 0;
    for (const [file, nodes] of byFile) {
        const text = fs.readFileSync(file, 'utf8');
        const lines = text.split('\n');
        // Edit bottom-up so earlier line ranges stay valid.
        const edits = [...nodes.values()].sort((a, b) => b.node.startPosition.row - a.node.startPosition.row);
        for (const { node, broken } of edits) {
            const startRow = node.startPosition.row;
            const endRow = node.endPosition.row;
            const leaves = collectUseLeaves(node).filter(
                (leaf) => !broken.has(`${leaf.segments.join('::')} as ${leaf.alias ?? ''}`),
            );
            removedLeaves += broken.size;
            if (leaves.length === 0) {
                lines.splice(startRow, endRow - startRow + 1);
                removedStatements += 1;
                continue;
            }
            const indent = /^\s*/.exec(lines[startRow])[0];
            lines.splice(startRow, endRow - startRow + 1, renderUse(indent, hasVisibility(node, 'pub'), leaves));
        }
        fs.writeFileSync(file, lines.join('\n'));
    }
    console.log(
        `[local-rust-check] removed ${removedLeaves} broken import(s): ${removedStatements} whole statement(s), ${byFile.size} file(s) touched`,
    );
}

// `use a::b::{C, d::E};` from the surviving leaves, wrapped like rustfmt would.
function renderUse(indent, isPublic, leaves) {
    const renderLeaf = (leaf) => (leaf.alias ? `${leaf.segments.join('::')} as ${leaf.alias}` : leaf.segments.join('::'));
    const head = `${isPublic ? 'pub ' : ''}use `;
    if (leaves.length === 1) {
        return `${indent}${head}${renderLeaf(leaves[0])};`;
    }
    // Long statements are wrapped one leaf per line, like rustfmt would.
    const flat = leaves.map(renderLeaf);
    const oneLine = `${indent}${head}{${flat.join(', ')}};`;
    if (oneLine.length <= 110) {
        return oneLine;
    }
    return [`${indent}${head}{`, ...flat.map((item) => `${indent}    ${item},`), `${indent}};`].join('\n');
}

// ---------------------------------------------------------------------------
// heuristics
// ---------------------------------------------------------------------------
function countWord(text, word) {
    const pattern = new RegExp(`(?<![A-Za-z0-9_])${word}(?![A-Za-z0-9_])`, 'g');
    return (text.match(pattern) ?? []).length;
}

function checkUnusedImports(analyzer, resolver) {
    for (const crate of analyzer.crates.values()) {
        for (const [file, info] of crate.files) {
            if (info.modulePath === null) {
                continue;
            }
            const visit = (node) => {
                if (node.type === 'use_declaration') {
                    if (hasVisibility(node, 'pub')) {
                        return;
                    }
                    const statement = node.text;
                    // Child modules reach the parent's imports through `use super::*`.
                    const prefix = `${info.modulePath}::`;
                    const rest = [...crate.files.values()]
                        .filter((other) => other === info || (other.modulePath ?? '').startsWith(prefix))
                        .map((other) => other.text)
                        .join('\n')
                        .replace(statement, '');
                    for (const leaf of collectUseLeaves(node)) {
                        if (leaf.glob) {
                            continue;
                        }
                        const localName = leaf.alias ?? (leaf.segments.at(-1) === 'self' ? leaf.segments.at(-2) : leaf.segments.at(-1));
                        if (!localName || localName === '*' || localName.startsWith('_')) {
                            continue;
                        }
                        if (countWord(rest, localName) === 0) {
                            const result = resolver.resolve(crate, info.modulePath, leaf.segments);
                            // Trait methods, macros and external-crate items are used without
                            // naming them; only a workspace item of another kind is certain.
                            const unverifiable = !result.ok || result.kind !== 'item' || result.itemType === 'trait';
                            report(
                                unverifiable ? 'unused-import?' : 'unused-import',
                                `${path.relative(REPO_ROOT, file)}:${node.startPosition.row + 1}`,
                                `\`${localName}\` from \`${leaf.segments.join('::')}\` is never named in this module or its children`,
                            );
                        }
                    }
                    return;
                }
                for (const child of namedChildren(node)) {
                    visit(child);
                }
            };
            visit(info.tree.rootNode);
        }
    }
}

function checkDeadPrivateItems(analyzer) {
    for (const crate of analyzer.crates.values()) {
        const texts = [...crate.files.values()].map((info) => info.text);
        for (const [modPath, module] of crate.modules) {
            for (const [name, item] of module.items) {
                if (name === '*' || item.kind === 'use' || item.kind === 'glob' || item.kind === 'extern crate') {
                    continue;
                }
                const node = item.node;
                if (!node || hasVisibility(node, 'pub') || name === 'main' || item.kind === 'module') {
                    continue;
                }
                // `#[global_allocator]`, `#[derive]`, `#[cfg(test)]`, `#[test]` … all make an
                // item reachable without a named reference.
                if (node.previousSibling?.type === 'attribute_item') {
                    continue;
                }
                // Trait impl / nested items are not module items by construction.
                let uses = 0;
                for (const text of texts) {
                    uses += countWord(text, name);
                    if (uses > 1) {
                        break;
                    }
                }
                if (uses <= 1) {
                    const file = module.file;
                    const own = crate.files.get(file);
                    const line = own.tree.rootNode.namedChildren.find((child) => child === node)?.startPosition.row ?? node.startPosition.row;
                    report(
                        'dead-code',
                        `${path.relative(REPO_ROOT, file)}:${line + 1}`,
                        `${item.kind} \`${name}\` in \`${modPath || '<root>'}\` is private and never referenced in ${crate.packageName}`,
                    );
                }
            }
        }
    }
}

function hasAttribute(node, keyword) {
    let sibling = node.previousSibling;
    while (sibling && sibling.type === 'attribute_item') {
        if (sibling.text.includes(keyword)) {
            return true;
        }
        sibling = sibling.previousSibling;
    }
    return false;
}

// ---------------------------------------------------------------------------
// style lints a line scan can see
// ---------------------------------------------------------------------------
// CI runs `cargo clippy --workspace --all-targets -- -D warnings`, so a style
// lint is a build failure and every fix costs a CI round. These rules mirror
// the lints that keep biting; each finding names the lint it stands for.
// The rules were calibrated on the clippy-clean tree of 12-18: anything they
// still report there was tuned away, so a finding now deserves a look. They
// cannot see types — a finding on code that is right as it is gets an
// `#[allow(...)]` or a trailing `// style: allow` on that line.
//
// A rule is [lint, pattern, detail, needsLiterals]. `detail` is a string, a
// function of the match returning a message or null, or — when the pattern is
// the marker `byLine` — a function of the code line returning messages.
// `needsLiterals` rules read the line with its string literals intact; the
// others read it with literals blanked out.
const byLine = Symbol('byLine');

function acronymsInName(code) {
    const messages = [];
    for (const name of code.matchAll(/\b[A-Z][A-Za-z0-9_]*\b/g)) {
        const word = name[0];
        // Constants (`MAX_RETRY_COUNT`) are not names under this lint.
        if (!/[a-z]/.test(word) || word.includes('_')) {
            continue;
        }
        for (const run of word.matchAll(/[A-Z]+/g)) {
            const followedByLower = /[a-z]/.test(word[run.index + run[0].length] ?? '');
            // The last capital of a run starts the next word: `OpenAIPreset`
            // holds the two-letter acronym AI, `HTTPRequest` a three-letter one.
            if (run[0].length - (followedByLower ? 1 : 0) >= 3) {
                messages.push(`upper_case_acronyms: ${word} has ${run[0].length - (followedByLower ? 1 : 0)} capitals in a row`);
                break;
            }
        }
    }
    return messages;
}

const STYLE_LINE_RULES = [
    ['useless_format', /\bformat!\(\s*("(?:[^"\\]|\\.)*")\s*\)/, (match) => (/[{}]/.test(match[1]) ? null : 'format! without arguments is a to_string()'), true],
    [
        'single_char_pattern',
        /\.(?:split|splitn|rsplit|rsplitn|split_terminator|rsplit_terminator|trim_matches|trim_start_matches|trim_end_matches|find|rfind|contains|starts_with|ends_with|split_once|rsplit_once)\(\s*"([^"\\]|\\.)"\s*[,)]/,
        (match) => (/^\\[nrt'"\\0]$/.test(match[1]) || match[1].length === 1 ? 'a single-character string pattern takes a char' : null),
        true,
    ],
    ['ptr_arg', /:\s*&(?:Vec|String|PathBuf)\s*<|:\s*&(?:String|PathBuf)\b/, 'owning type behind a reference: take a slice / &str / &Path'],
    ['ok_expect', /\.ok\(\)\s*\.expect\(/, 'expect() on the Result itself; unwrap_or_else / match when the error has no Debug'],
    ['comparison_to_empty', /[!=]=\s*""|""\s*[!=]=/, 'compare with is_empty()', true],
    ['bool_comparison', /\b(?:true|false)\s*[!=]=|[\w)\]]\s*[!=]=\s*(?:true|false)\b/, 'a boolean does not need == true'],
    ['redundant_pattern_matching', /\bif\s+let\s+(?:Ok|Some|Err)\(_\)\s*=/, 'is_ok() / is_some() / is_err()'],
    ['redundant_field_names', /[{,]\s*(\w+)\s*:\s*\1\s*[,}]/, 'field: field can be just field'],
    ['question_mark', /\bif\s+let\s+Err\((\w+)\)\s*=\s*[^{\n]+\{\s*return\s+Err\(\1\);?\s*\}/, 'the ? operator does this'],
    ['map_or_none', /\.map_or\(\s*None\s*,\s*\|\w+\|\s*Some\(/, 'and_then(|x| ...) instead of map_or(None, |x| Some(..))'],
    ['flat_map_identity', /\.flat_map\(\s*\|(\w+)\|\s*\1\s*\)/, 'flatten() instead of flat_map(|x| x)'],
    ['unnecessary_sort_by', /\.sort_by\(\s*\|(\w+),\s*(\w+)\|\s*\1\.cmp\(\2\)\s*\)/, 'sort() orders by cmp already'],
    ['suspicious_map', /\.map\(\s*\|(\w+)\|\s*\1\s*=[^=]/, 'map closure only assigns to its argument'],
    ['self_assignment', /^\s*([\w.]+)\s*=\s*\1\s*;/, 'a variable is assigned to itself'],
    // `entry.id == id` compares a field with a local: not the same operand.
    ['eq_op', /(?<![.\w])([A-Za-z_]\w*)\s*(?:==|!=|<=|>=|&&|\|\|)\s*\1\b/, 'both sides of the comparison are the same'],
    [
        'logic_bug',
        /\b([A-Za-z_]\w*)\s*([&|])\s*!\s*\1\b/,
        (match, line) => {
            // `|value| !value…` is a closure, not `value | !value`.
            const before = line[match.index - 1];
            return match[2] === '|' && before === '|' ? null : 'x & !x is always false, x | !x always true';
        },
    ],
    ['needless_for_each', /\.(?:iter|iter_mut|into_iter)\(\)\s*\.for_each\(/, 'a for loop reads better than for_each'],
    ['obfuscated_if_else', /\bif\s+[^\n{]+\{\s*(?:true|false)\s*\}\s*else\s*\{\s*(?:true|false)\s*\}/, 'the condition is already the boolean'],
    ['mut_mut', /&mut\s+&mut/, '&mut &mut T'],
    ['to_string_in_format_args', /\b(?:format|write|writeln|print|println|eprint|eprintln)!\([^)]*"\{\}",\s*[^,)]+\.to_string\(\)\s*\)/, '{} already displays the value'],
    ['wrong_self_convention', /\bfn\s+(?:is|has|can|should)_\w*\(\s*(?:mut\s+)?self\b|\bfn\s+(?:to|as)_\w*\(\s*&mut\s+self|\bfn\s+into_\w*\(\s*&(?:mut\s+)?self/, 'the name and the kind of self disagree'],
    ['match_single_binding', /\bmatch\s+[^{=\n]+\{\s*_\s*=>/, 'match x { _ => .. } is just the body'],
    ['assign_op_pattern', /^\s*(\w+)\s*=\s*\1\s*[+\-*/%]\s/, 'use the compound assignment'],
    ['needless_question_mark', /\b(?:Ok|Some)\(\s*[\w.]+\s*\?\s*\)/, 'x? already yields the value'],
    ['byte_char_slices', /&b?"[^"]*"\[\.\.\]/, 'a &str does not need [..]', true],
    ['iter_cloned_collect', /\.iter\(\)\s*\.cloned\(\)\s*\.collect\(\)/, 'to_vec() clones the slice'],
    // rustc only lintes a plain value in parentheses, not a grouped expression.
    ['unused_parens', /\b(?:if|while)\s+\(\s*[\w.]+(?:\(\))?\s*\)/, 'no parentheses around the condition'],
];

/** Blanks string and char literals out so rules look at code only. */
function stripLiterals(line) {
    return line
        .replace(/"(?:[^"\\]|\\.)*"/g, '""')
        .replace(/\bb'(?:[^'\\\n]|\\.)'/g, "''")
        .replace(/'(?:[^'\\\n]|\\.)'/g, "''");
}

function codeOf(line) {
    return stripLiterals(line.replace(/\s\/\/.*$/, ''));
}

/** Line on which the block opened at `start` (a line ending in `{`) closes. */
function blockEndLine(lines, start) {
    // The opening line may also close a previous block (`} else if … {`).
    let depth = 1;
    for (let index = start + 1; index < lines.length; index++) {
        for (const ch of codeOf(lines[index])) {
            if (ch === '{') depth++;
            else if (ch === '}' && --depth === 0) return index;
        }
    }
    return -1;
}

function isSnakeCase(name) {
    return !/[A-Z]/.test(name) && !/__/.test(name.replace(/^_+/, ''));
}

function isCamelCase(name) {
    return /^_?[A-Z][A-Za-z0-9]*$/.test(name);
}

function isScreamingCase(name) {
    return /^_?[A-Z0-9_]+$/.test(name);
}

function checkClippyStyle(analyzer) {
    for (const crate of analyzer.crates.values()) {
        for (const [file, info] of crate.files) {
            const rel = path.relative(REPO_ROOT, file);
            const lines = info.text.split('\n');
            const allowed = (line) => /style:\s*allow/.test(lines[line] ?? '') || /style:\s*allow/.test(lines[line - 1] ?? '');
            const here = (line, message) => {
                if (!allowed(line)) {
                    report('clippy-style', `${rel}:${line + 1}`, message);
                }
            };
            for (let index = 0; index < lines.length; index++) {
                const trimmed = lines[index].trim();
                if (trimmed.startsWith('//') || trimmed.startsWith('/*') || trimmed.startsWith('*')) {
                    continue;
                }
                const withoutComment = lines[index].replace(/\s\/\/.*$/, '');
                const code = stripLiterals(withoutComment);
                for (const [lint, pattern, detail, needsLiterals] of STYLE_LINE_RULES) {
                    const subject = needsLiterals ? withoutComment : code;
                    if (pattern === byLine) {
                        for (const message of detail(subject)) {
                            here(index, message);
                        }
                        continue;
                    }
                    const match = pattern.exec(subject);
                    if (!match) {
                        continue;
                    }
                    const message = typeof detail === 'function' ? detail(match, subject) : detail;
                    if (message) {
                        here(index, `${lint}: ${message}`);
                    }
                }
                // `collapsible_if`: the outer `if` block holds one inner `if` and nothing else.
                if (/\bif\b[^{]*\{\s*$/.test(code)) {
                    let next = index + 1;
                    while (next < lines.length && lines[next].trim() === '') {
                        next++;
                    }
                    const outerEnd = blockEndLine(lines, index);
                    // `if let` (and let chains) cannot merge into `&&`.
                    const hasLet = /\blet\b/.test(lines[index]) || /\blet\b/.test(lines[next] ?? '');
                    if (!hasLet && /^\s*if\b/.test(lines[next] ?? '') && outerEnd !== -1 && blockEndLine(lines, next) === outerEnd) {
                        here(index, 'collapsible_if: the outer if holds nothing but the inner if');
                    }
                }
            }

            const root = info.tree.rootNode;
            const visitFunctions = (node) => {
                if (node.type === 'function_item') {
                    const name = node.childForFieldName('name')?.text ?? '';
                    if (!isSnakeCase(name)) {
                        here(node.startPosition.row, `non_snake_case: function ${name}`);
                    }
                    const parameters = node.childForFieldName('parameters');
                    const count = parameters
                        ? [...namedChildren(parameters)].filter((child) => child.type !== 'comment').length
                        : 0;
                    // Clippy's `too_many_arguments` threshold is 7; `self` counts.
                    if (count > 7) {
                        here(node.startPosition.row, `too_many_arguments: ${name} takes ${count} parameters`);
                    }
                    const body = node.childForFieldName('body');
                    if (body?.type === 'block') {
                        const last = [...namedChildren(body)].filter((child) => child.type !== 'comment').at(-1);
                        if (last?.type === 'expression_statement' && last.namedChildren.at(-1)?.type === 'return_expression') {
                            here(last.startPosition.row, `needless_return: a return as the last statement of ${name}`);
                        }
                    }
                }
                for (const child of namedChildren(node)) {
                    visitFunctions(child);
                }
            };
            visitFunctions(root);

            const items = [...namedChildren(root)].filter(
                (child) => !['line_comment', 'block_comment', 'attribute_item'].includes(child.type),
            );
            // A `#[cfg(test)]` module must be the last item of its file.
            // Only inline modules count: `#[cfg(test)] mod tests;` is followed by other items by design.
            const testModule = items.findIndex(
                (child) => child.type === 'mod_item' && child.childForFieldName('body') && hasAttribute(child, 'cfg(test)'),
            );
            const firstTrailing = testModule === -1 ? undefined : items[testModule + 1];
            if (testModule !== -1 && firstTrailing) {
                here(firstTrailing.startPosition.row, 'items_after_test_module: items follow the test module; move the module to the end');
            }
            // Modules are walked, impl and trait blocks are not: clippy exempts
            // their associated items from the lifetime and acronym rules.
            const visitItems = (node) => {
                for (const child of namedChildren(node)) {
                    if (['line_comment', 'block_comment', 'attribute_item'].includes(child.type)) {
                        continue;
                    }
                    if (child.type === 'mod_item') {
                        visitItems(child);
                        continue;
                    }
                    if (['impl_item', 'trait_item', 'function_item', 'foreign_mod_item'].includes(child.type)) {
                        continue;
                    }
                    const name = child.childForFieldName('name')?.text ?? '';
                    const line = child.startPosition.row;
                    if (['struct_item', 'enum_item', 'union_item', 'trait_item', 'type_item'].includes(child.type)) {
                        if (name && !isCamelCase(name)) {
                            here(line, `non_camel_case_types: type ${name}`);
                        }
                        for (const message of acronymsInName(name)) {
                            here(line, message);
                        }
                    } else if (['const_item', 'static_item'].includes(child.type)) {
                        if (name && !isScreamingCase(name)) {
                            here(line, `non_upper_case_globals: ${name} is a ${child.type === 'const_item' ? 'const' : 'static'}`);
                        }
                        // Only reachable (`pub`) items are exempt from the lifetime rule.
                        if (!hasVisibility(child, 'pub') && /&'static/.test(child.text)) {
                            here(line, `redundant_static_lifetimes: ${name} is static by default; drop the lifetime`);
                        }
                    }
                }
            };
            visitItems(root);
        }
    }
}

// ---------------------------------------------------------------------------
// main
// ---------------------------------------------------------------------------
async function main() {
    const { Parser, Language, wasm } = await loadTreeSitter();
    await Parser.init();
    const language = await Language.load(wasm);
    const parser = new Parser();
    parser.setLanguage(language);

    const workspace = readWorkspace();
    const crates = loadCrates(workspace);
    const analyzer = new Analyzer(parser, crates);
    const resolver = new Resolver(crates);
    await analyzer.analyzeAll();
    if (!only || only === 'path') {
        checkPaths(analyzer, resolver);
    }
    if (!only || only === 'registry') {
        checkRegistry(analyzer);
    }
    if (!only || only === 'workspace') {
        checkWorkspaceDependencies(crates, workspace);
    }
    if (!only || only === 'clippy-style') {
        checkClippyStyle(analyzer);
    }
    const heuristics = [];
    if (!only || HEURISTIC_CHECKS.includes(only)) {
        if (!quietHeuristics) {
            const before = findings.length;
            if (!only || only === 'unused-import') {
                checkUnusedImports(analyzer, resolver);
            }
            if (!only || only === 'dead-code') {
                checkDeadPrivateItems(analyzer);
            }
            heuristics.push(...findings.splice(before));
        }
    }

    if (fixUses) {
        applyUseFixes();
        process.exit(0);
    }
    const hard = findings.filter((finding) => HARD_CHECKS.includes(finding.check));
    const print = (list) => {
        const grouped = new Map();
        for (const finding of list) {
            if (!grouped.has(finding.check)) {
                grouped.set(finding.check, []);
            }
            grouped.get(finding.check).push(finding);
        }
        for (const [check, items] of grouped) {
            console.log(`\n[${check}] ${items.length}`);
            for (const item of items.slice(0, Number(process.env.LRC_MAX ?? 80))) {
                console.log(`  ${item.location}: ${item.message}`);
            }
            if (items.length > 80) {
                console.log(`  … ${items.length - 80} more`);
            }
        }
    };
    print(hard);
    if (heuristics.length) {
        print(heuristics);
    }
    const files = [...crates.values()].reduce((sum, crate) => sum + crate.files.size, 0);
    console.log(`\n[local-rust-check] ${crates.size} crates, ${files} files; hard=${hard.length} heuristic=${heuristics.length}`);
    process.exit(hard.length + heuristics.length > 0 ? 1 : 0);
}

await main();
