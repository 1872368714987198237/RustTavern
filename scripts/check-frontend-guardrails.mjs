import fs from 'node:fs/promises';
import path from 'node:path';
import { init, parse } from 'es-module-lexer';

const DEFAULT_BASELINE_PATH = 'scripts/guardrails/frontend-lines-baseline.json';
const DEFAULT_MAX_FILE_LINES = 500;

const OVER_MAX_WHITELIST = new Set([
    'src/host/main/perf/perf-hud.js',
]);

const REACT_WEB_ROOT = 'web/src';
const REACT_MAX_FILE_LINES = 250;
const REACT_LAYER_RANK = new Map([
    ['app', 5],
    ['pages', 4],
    ['features', 3],
    ['entities', 2],
    ['shared', 1],
    ['generated', 0],
]);
const REACT_FORBIDDEN_ENGINE_PACKAGES = new Set(['marked', 'markdown-it', 'comrak', 'dompurify']);
const REACT_SOURCE_EXTENSIONS = new Set(['.ts', '.tsx', '.mts']);

function toPosixPath(value) {
    return String(value).replace(/\\/g, '/');
}

function isFilePathImport(specifier) {
    return typeof specifier === 'string' && (specifier.startsWith('.') || specifier.startsWith('/'));
}

async function pathExists(candidate) {
    try {
        await fs.access(candidate);
        return true;
    } catch {
        return false;
    }
}

async function resolveImportPath({ importerPath, specifier, repoRoot }) {
    if (!specifier || !isFilePathImport(specifier) || specifier.startsWith('/')) {
        return null;
    }

    const baseDir = path.dirname(importerPath);
    const rawResolved = path.resolve(baseDir, specifier);

    const candidates = [];
    if (path.extname(rawResolved)) {
        candidates.push(rawResolved);
    } else {
        candidates.push(`${rawResolved}.js`, `${rawResolved}.mjs`, `${rawResolved}.ts`, `${rawResolved}.mts`);
        candidates.push(path.join(rawResolved, 'index.js'), path.join(rawResolved, 'index.mjs'), path.join(rawResolved, 'index.ts'));
    }

    for (const candidate of candidates) {
        const rel = path.relative(repoRoot, candidate);
        if (rel.startsWith('..') || path.isAbsolute(rel)) {
            continue;
        }

        if (await pathExists(candidate)) {
            return candidate;
        }
    }

    return null;
}

function layerOf(posixRepoRelativePath) {
    const normalized = `/${posixRepoRelativePath}`;
    if (normalized.includes('/src/host/main/kernel/')) return 'kernel';
    if (normalized.includes('/src/host/main/ports/')) return 'ports';
    if (normalized.includes('/src/host/main/adapters/')) return 'adapters';
    if (normalized.includes('/src/host/main/services/')) return 'services';
    if (normalized.includes('/src/host/main/routes/')) return 'routes';
    return null;
}

function isInsideHostScope(posixRepoRelativePath) {
    return posixRepoRelativePath.startsWith('src/host/main/')
        || posixRepoRelativePath === 'src/init.js'
        || posixRepoRelativePath === 'src/host-main.js'
        || posixRepoRelativePath === 'src/host-bridge.js';
}

function parseArgs(argv) {
    const args = {
        baselinePath: DEFAULT_BASELINE_PATH,
        updateBaseline: false,
        verbose: false,
    };

    for (let index = 0; index < argv.length; index += 1) {
        const token = argv[index];
        if (token === '--baseline') {
            args.baselinePath = String(argv[index + 1] || '').trim() || args.baselinePath;
            index += 1;
            continue;
        }
        if (token === '--update-baseline') {
            args.updateBaseline = true;
            continue;
        }
        if (token === '--verbose') {
            args.verbose = true;
            continue;
        }
    }

    return args;
}

async function readTextFile(filePath) {
    return fs.readFile(filePath, 'utf8');
}

function countLines(text) {
    if (text.length === 0) {
        return 0;
    }

    // Count '\n' characters; if the file doesn't end with a newline, add 1.
    // This matches common tooling expectations and avoids counting a trailing
    // newline as an extra empty line.
    let newlines = 0;
    for (let index = 0; index < text.length; index += 1) {
        if (text.charCodeAt(index) === 10) {
            newlines += 1;
        }
    }

    return text.charCodeAt(text.length - 1) === 10 ? newlines : newlines + 1;
}

async function listHostFiles(repoRoot) {
    const targets = [
        'src/init.js',
        'src/host-main.js',
        'src/host-bridge.js',
    ];

    const mainDir = path.join(repoRoot, 'src', 'tauri', 'main');
    const stack = [mainDir];

    while (stack.length > 0) {
        const current = stack.pop();
        let entries;
        try {
            entries = await fs.readdir(current, { withFileTypes: true });
        } catch {
            continue;
        }

        for (const entry of entries) {
            const fullPath = path.join(current, entry.name);
            if (entry.isDirectory()) {
                stack.push(fullPath);
                continue;
            }

            const ext = path.extname(entry.name).toLowerCase();
            if (ext !== '.js' && ext !== '.mjs' && ext !== '.ts' && ext !== '.mts') {
                continue;
            }

            targets.push(toPosixPath(path.relative(repoRoot, fullPath)));
        }
    }

    return Array.from(new Set(targets))
        .filter((p) => isInsideHostScope(p))
        .sort();
}

async function loadBaseline(repoRoot, baselinePath) {
    const baselineAbsPath = path.isAbsolute(baselinePath)
        ? baselinePath
        : path.join(repoRoot, baselinePath);

    const raw = await readTextFile(baselineAbsPath);
    const parsed = JSON.parse(raw);

    const maxLinesByPath = parsed?.maxLinesByPath && typeof parsed.maxLinesByPath === 'object'
        ? parsed.maxLinesByPath
        : {};

    return {
        absPath: baselineAbsPath,
        raw: parsed,
        maxLinesByPath: Object.fromEntries(Object.entries(maxLinesByPath).map(([k, v]) => [toPosixPath(k), Number(v)])),
    };
}

async function maybeUpdateBaseline({ repoRoot, baseline, hostFiles, filesByPath }) {
    if (!baseline.raw || !baseline.absPath) {
        throw new Error('Baseline is unavailable');
    }

    const next = { ...baseline.raw, maxLinesByPath: { ...(baseline.raw.maxLinesByPath || {}) } };
    let changed = false;

    for (const [posixPath, maxLines] of Object.entries(baseline.maxLinesByPath)) {
        if (!hostFiles.includes(posixPath)) {
            console.error(`[guardrails] Baseline path missing from host scope: ${posixPath}`);
            console.error(`[guardrails] Remove it from ${toPosixPath(path.relative(repoRoot, baseline.absPath))} or adjust scope.`);
            process.exitCode = 1;
            return;
        }

        const currentLines = filesByPath[posixPath]?.lines;
        if (typeof currentLines !== 'number' || Number.isNaN(currentLines)) {
            continue;
        }

        // Only allow tightening (reducing) baselines automatically.
        if (currentLines < maxLines) {
            next.maxLinesByPath[posixPath] = currentLines;
            changed = true;
        }
    }

    if (!changed) {
        console.log('[guardrails] Baseline unchanged (no reductions detected).');
        return;
    }

    const output = `${JSON.stringify(next, null, 2)}\n`;
    await fs.writeFile(baseline.absPath, output, 'utf8');
    console.log(`[guardrails] Updated baseline (tightened) at ${toPosixPath(path.relative(repoRoot, baseline.absPath))}`);
}

function isReactWebTestFile(posixRepoRelativePath) {
    return /\.test\.(ts|tsx)$/.test(posixRepoRelativePath);
}

function isReactWebGeneratedFile(posixRepoRelativePath) {
    return posixRepoRelativePath.startsWith(`${REACT_WEB_ROOT}/generated/`);
}

function reactWebLayerOf(posixRepoRelativePath) {
    const prefix = `${REACT_WEB_ROOT}/`;
    if (!posixRepoRelativePath.startsWith(prefix)) {
        return null;
    }

    const [layer] = posixRepoRelativePath.slice(prefix.length).split('/');
    return REACT_LAYER_RANK.has(layer) ? layer : null;
}

function reactWebSubFolderOf(posixRepoRelativePath, layer) {
    const prefix = `${REACT_WEB_ROOT}/${layer}/`;
    if (!posixRepoRelativePath.startsWith(prefix)) {
        return null;
    }

    const [folder] = posixRepoRelativePath.slice(prefix.length).split('/');
    return folder || null;
}

async function listReactWebFiles(repoRoot) {
    const webSrcDir = path.join(repoRoot, ...REACT_WEB_ROOT.split('/'));
    if (!(await pathExists(webSrcDir))) {
        return null;
    }

    const files = [];
    const stack = [webSrcDir];

    while (stack.length > 0) {
        const current = stack.pop();
        let entries;
        try {
            entries = await fs.readdir(current, { withFileTypes: true });
        } catch {
            continue;
        }

        for (const entry of entries) {
            const fullPath = path.join(current, entry.name);
            if (entry.isDirectory()) {
                stack.push(fullPath);
                continue;
            }

            if (!REACT_SOURCE_EXTENSIONS.has(path.extname(entry.name).toLowerCase())) {
                continue;
            }

            files.push(toPosixPath(path.relative(repoRoot, fullPath)));
        }
    }

    return files.sort();
}

function stripJsComments(source) {
    let output = '';
    let index = 0;
    let quote = null;

    while (index < source.length) {
        const char = source[index];
        const next = source[index + 1];

        if (quote) {
            output += char;
            if (char === '\\' && index + 1 < source.length) {
                output += next;
                index += 2;
                continue;
            }
            if (char === quote) {
                quote = null;
            }
            index += 1;
            continue;
        }

        if (char === "'" || char === '"' || char === '`') {
            quote = char;
            output += char;
            index += 1;
            continue;
        }

        if (char === '/' && next === '/') {
            while (index < source.length && source[index] !== '\n') {
                index += 1;
            }
            continue;
        }

        if (char === '/' && next === '*') {
            index += 2;
            while (index < source.length && !(source[index] === '*' && source[index + 1] === '/')) {
                if (source[index] === '\n') {
                    output += '\n';
                }
                index += 1;
            }
            index += 2;
            continue;
        }

        output += char;
        index += 1;
    }

    return output;
}

const REACT_IMPORT_SPECIFIER_PATTERNS = [
    /\b(?:import|export)\s+(?:type\s+)?[\w*\s{},$]+\s+from\s+['"]([^'"]+)['"]/g,
    /\bimport\s+['"]([^'"]+)['"]/g,
    /\bimport\s*\(\s*['"]([^'"]+)['"]\s*\)/g,
];

function regexModuleSpecifiers(source) {
    const stripped = stripJsComments(source);
    const specifiers = new Set();

    for (const pattern of REACT_IMPORT_SPECIFIER_PATTERNS) {
        pattern.lastIndex = 0;
        for (const match of stripped.matchAll(pattern)) {
            if (match[1]) {
                specifiers.add(match[1]);
            }
        }
    }

    return Array.from(specifiers);
}

async function extractReactModuleSpecifiers(text, posixRepoRelativePath) {
    // es-module-lexer handles TS but cannot parse TSX/JSX; fall back to a regex matcher then.
    if (!posixRepoRelativePath.endsWith('.tsx')) {
        try {
            const [imports] = parse(stripJsComments(text));
            const specifiers = imports
                .map((entry) => entry?.n)
                .filter((specifier) => typeof specifier === 'string' && specifier.length > 0);
            if (specifiers.length > 0) {
                return Array.from(new Set(specifiers));
            }
        } catch {
            // Fall through to regex extraction.
        }
    }

    return regexModuleSpecifiers(text);
}

function resolveReactWebSpecifier(importerPosixPath, specifier) {
    if (typeof specifier !== 'string') {
        return null;
    }

    let resolved;
    if (specifier.startsWith('@/')) {
        resolved = path.posix.normalize(`${REACT_WEB_ROOT}/${specifier.slice(2)}`);
    } else if (specifier.startsWith('./') || specifier.startsWith('../')) {
        resolved = path.posix.normalize(path.posix.join(path.posix.dirname(importerPosixPath), specifier));
    } else {
        return null;
    }

    if (!resolved.startsWith(`${REACT_WEB_ROOT}/`)) {
        return null;
    }

    return resolved;
}

function packageNameOfSpecifier(specifier) {
    if (specifier.startsWith('.') || specifier.startsWith('/') || specifier.startsWith('@/')) {
        return null;
    }

    if (specifier.startsWith('@')) {
        const parts = specifier.split('/');
        return parts.length >= 2 ? `${parts[0]}/${parts[1]}` : parts[0];
    }

    return specifier.split('/')[0];
}

function isReactWebFetchAllowed(posixRepoRelativePath) {
    if (posixRepoRelativePath.startsWith(`${REACT_WEB_ROOT}/shared/api/`)) {
        return true;
    }

    return /^web\/src\/features\/[^/]+\/api\.ts$/.test(posixRepoRelativePath);
}

async function checkReactWebGuardrails(repoRoot) {
    const files = await listReactWebFiles(repoRoot);
    const result = {
        files: files || [],
        lineErrors: [],
        importErrors: [],
        engineErrors: [],
        fetchErrors: [],
    };

    if (!files) {
        console.log('[guardrails] React web guardrails skipped (web/src not found)');
        return result;
    }

    for (const posixPath of files) {
        const text = await readTextFile(path.join(repoRoot, posixPath));
        const isTest = isReactWebTestFile(posixPath);
        const isGenerated = isReactWebGeneratedFile(posixPath);

        if (!isTest && !isGenerated) {
            const lines = countLines(text);
            if (lines > REACT_MAX_FILE_LINES) {
                result.lineErrors.push(`${posixPath}: ${lines} lines (max ${REACT_MAX_FILE_LINES})`);
            }
        }

        const specifiers = await extractReactModuleSpecifiers(text, posixPath);

        for (const specifier of specifiers) {
            const packageName = packageNameOfSpecifier(specifier);
            if (packageName && REACT_FORBIDDEN_ENGINE_PACKAGES.has(packageName)) {
                result.engineErrors.push(`${posixPath}: must not import "${specifier}" (regex/Markdown engines run only in the Rust backend)`);
                continue;
            }

            if (packageName === 'showdown' && !posixPath.startsWith(`${REACT_WEB_ROOT}/features/statusbar/`)) {
                result.engineErrors.push(`${posixPath}: "showdown" may only be imported inside web/src/features/statusbar/ (Tavern-Helper shim)`);
            }

            if (isTest) {
                continue;
            }

            const importeePosix = resolveReactWebSpecifier(posixPath, specifier);
            if (!importeePosix) {
                continue;
            }

            const importerLayer = reactWebLayerOf(posixPath);
            const importeeLayer = reactWebLayerOf(importeePosix);
            if (!importerLayer || !importeeLayer) {
                continue;
            }

            const importerRank = REACT_LAYER_RANK.get(importerLayer);
            const importeeRank = REACT_LAYER_RANK.get(importeeLayer);

            if (importerRank < importeeRank) {
                result.importErrors.push(`${posixPath}: layer "${importerLayer}" must not import higher layer "${importeeLayer}" (${specifier})`);
                continue;
            }

            if (importerLayer === 'features' && importeeLayer === 'features') {
                const importerFeature = reactWebSubFolderOf(posixPath, 'features');
                const importeeFeature = reactWebSubFolderOf(importeePosix, 'features');
                if (importerFeature !== importeeFeature) {
                    result.importErrors.push(`${posixPath}: features must not import other features (${specifier})`);
                }
            }

            if (importerLayer === 'pages' && importeeLayer === 'pages') {
                const importerPage = reactWebSubFolderOf(posixPath, 'pages');
                const importeePage = reactWebSubFolderOf(importeePosix, 'pages');
                if (importerPage !== importeePage) {
                    result.importErrors.push(`${posixPath}: pages must not import other pages (${specifier})`);
                }
            }
        }

        if (!isTest && !isGenerated && !isReactWebFetchAllowed(posixPath) && /\bfetch\s*\(/.test(stripJsComments(text))) {
            result.fetchErrors.push(`${posixPath}: raw fetch( is only allowed in web/src/shared/api/ or web/src/features/*/api.ts`);
        }
    }

    console.log(`[guardrails] React web files checked (${files.length})`);
    return result;
}

function appendErrorSection(errors, title, messages) {
    if (messages.length === 0) {
        return;
    }
    errors.push(title);
    for (const message of messages) {
        errors.push(`- ${message}`);
    }
}

async function main() {
    const repoRoot = process.cwd();

    // Basic sanity check to avoid writing baselines into the wrong directory.
    if (!(await pathExists(path.join(repoRoot, 'package.json')))) {
        throw new Error(`package.json not found in cwd: ${repoRoot}`);
    }

    const args = parseArgs(process.argv.slice(2));
    const baseline = await loadBaseline(repoRoot, args.baselinePath);
    const hostFiles = await listHostFiles(repoRoot);

    const filesByPath = {};
    const lineErrors = [];
    const contractErrors = [];

    for (const posixPath of hostFiles) {
        const absPath = path.join(repoRoot, posixPath);
        const text = await readTextFile(absPath);
        const lines = countLines(text);

        filesByPath[posixPath] = { absPath, lines, text };

        const baselineMax = baseline.maxLinesByPath[posixPath];
        if (Number.isFinite(baselineMax)) {
            if (lines > baselineMax) {
                lineErrors.push(`${posixPath}: ${lines} lines (baseline max ${baselineMax})`);
            }
            continue;
        }

        if (OVER_MAX_WHITELIST.has(posixPath)) {
            continue;
        }

        if (lines > DEFAULT_MAX_FILE_LINES) {
            lineErrors.push(`${posixPath}: ${lines} lines (max ${DEFAULT_MAX_FILE_LINES})`);
        }

        if (layerOf(posixPath) === 'routes' && /\bwindow\b/.test(text)) {
            contractErrors.push(`${posixPath}: routes must not reference window (use adapters/services)`);
        }

        if (posixPath === 'src/host/main/routes/resource-routes.js') {
            const forbiddenStaticRoutes = [
                "router.get('/thumbnail'",
                "router.get('/user/files/",
                "router.get('/User%20Avatars/",
                "router.get('/User Avatars/",
            ];

            if (forbiddenStaticRoutes.some((needle) => text.includes(needle))) {
                contractErrors.push(`${posixPath}: static file/thumbnail endpoints must be served as browser resources (remove JS route handler)`);
            }
        }
    }

    if (args.updateBaseline) {
        await maybeUpdateBaseline({ repoRoot, baseline, hostFiles, filesByPath });
    }

    await init;

    const importErrors = [];

    const getRepoRelativePosix = (absPath) => toPosixPath(path.relative(repoRoot, absPath));

    for (const posixPath of hostFiles) {
        const { absPath, text } = filesByPath[posixPath] || {};
        if (!absPath || typeof text !== 'string') {
            continue;
        }

        const importerLayer = layerOf(posixPath);
        if (!importerLayer) {
            continue;
        }

        let imports;
        try {
            [imports] = parse(text);
        } catch (error) {
            importErrors.push(`${posixPath}: failed to parse imports (${error?.message || error})`);
            continue;
        }

        for (const entry of imports) {
            const specifier = entry?.n;
            if (!isFilePathImport(specifier)) {
                continue;
            }

            const resolvedAbsPath = await resolveImportPath({ importerPath: absPath, specifier, repoRoot });
            if (!resolvedAbsPath) {
                continue;
            }

            const importeePosix = getRepoRelativePosix(resolvedAbsPath);
            const importeeLayer = layerOf(importeePosix);
            if (!importeeLayer) {
                continue;
            }

            if (importerLayer === 'kernel' && (importeeLayer === 'services' || importeeLayer === 'routes' || importeeLayer === 'adapters')) {
                importErrors.push(`${posixPath}: kernel must not import ${importeeLayer} (${specifier})`);
            }

            if (importerLayer === 'ports' && (importeeLayer === 'services' || importeeLayer === 'routes' || importeeLayer === 'adapters')) {
                importErrors.push(`${posixPath}: ports must not import ${importeeLayer} (${specifier})`);
            }

            if (importerLayer === 'services' && importeeLayer === 'routes') {
                importErrors.push(`${posixPath}: services must not import routes (${specifier})`);
            }
        }
    }

    const reactWeb = await checkReactWebGuardrails(repoRoot);

    if (args.verbose) {
        console.log(`[guardrails] Host files checked (${hostFiles.length}):`);
        for (const p of hostFiles) {
            console.log(`- ${p}`);
        }
        if (reactWeb.files.length > 0) {
            console.log(`[guardrails] React web files checked (${reactWeb.files.length}):`);
            for (const p of reactWeb.files) {
                console.log(`- ${p}`);
            }
        }
    }

    const errors = [];
    if (lineErrors.length > 0) {
        errors.push('Line budget violations:');
        for (const message of lineErrors) {
            errors.push(`- ${message}`);
        }
    }

    if (importErrors.length > 0) {
        errors.push('Dependency boundary violations:');
        for (const message of importErrors) {
            errors.push(`- ${message}`);
        }
    }

    if (contractErrors.length > 0) {
        errors.push('Contract violations:');
        for (const message of contractErrors) {
            errors.push(`- ${message}`);
        }
    }

    appendErrorSection(errors, `React web line budget violations (max ${REACT_MAX_FILE_LINES} lines):`, reactWeb.lineErrors);
    appendErrorSection(errors, 'React web dependency boundary violations:', reactWeb.importErrors);
    appendErrorSection(errors, 'React web backend-engine violations:', reactWeb.engineErrors);
    appendErrorSection(errors, 'React web API-layer violations:', reactWeb.fetchErrors);

    if (errors.length > 0) {
        console.error(`[guardrails] FAILED\n${errors.join('\n')}`);
        console.error('[guardrails] Tip: split logic into smaller modules (<= 500 lines) and keep kernel/services/routes boundaries clean.');
        process.exitCode = 1;
        return;
    }

    console.log('[guardrails] OK');
}

main().catch((error) => {
    console.error('[guardrails] ERROR', error);
    process.exitCode = 1;
});
