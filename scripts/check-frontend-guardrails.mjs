import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const REACT_WEB_ROOT = 'web/src';
const REACT_MAX_FILE_LINES = 250;
const REACT_LAYER_RANK = new Map([
    ['app', 0],
    ['pages', 1],
    ['features', 2],
    ['entities', 3],
    ['shared', 4],
    ['generated', 5],
]);
const REACT_FORBIDDEN_ENGINE_PACKAGES = new Set(['marked', 'markdown-it', 'comrak', 'dompurify']);
const REACT_SOURCE_EXTENSIONS = new Set(['.ts', '.tsx', '.mts', '.js', '.jsx']);
const REACT_FETCH_PATTERN = /\b(?:fetch|axios|XMLHttpRequest)\b/;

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

function parseArgs(argv) {
    const args = { help: false };
    for (const arg of argv) {
        if (arg === '--help' || arg === '-h') {
            args.help = true;
        }
    }
    return args;
}

async function readTextFile(filePath) {
    return fs.readFile(filePath, 'utf8');
}

function countLines(text) {
    return text.split(/\r?\n/).length;
}

function isReactWebTestFile(posixRepoRelativePath) {
    return /\.(test|spec)\.(ts|tsx|mts|js|jsx)$/.test(posixRepoRelativePath);
}

function isReactWebGeneratedFile(posixRepoRelativePath) {
    return posixRepoRelativePath.startsWith(`${REACT_WEB_ROOT}/generated/`);
}

function reactWebLayerOf(posixRepoRelativePath) {
    const prefix = `${REACT_WEB_ROOT}/`;
    if (!posixRepoRelativePath.startsWith(prefix)) {
        return null;
    }
    const rest = posixRepoRelativePath.slice(prefix.length);
    const segments = rest.split('/');
    // A bare layer directory (e.g. `web/src/generated`) is that layer; other
    // top-level entry files (e.g. main.tsx) sit at the top of the FSD graph.
    if (segments.length === 1) {
        return REACT_LAYER_RANK.has(segments[0]) ? segments[0] : 'app';
    }
    return REACT_LAYER_RANK.has(segments[0]) ? segments[0] : null;
}

function reactWebSubFolderOf(posixRepoRelativePath, layer) {
    const prefix = `${REACT_WEB_ROOT}/${layer}/`;
    if (!posixRepoRelativePath.startsWith(prefix)) {
        return null;
    }
    const rest = posixRepoRelativePath.slice(prefix.length);
    const index = rest.indexOf('/');
    return index === -1 ? null : rest.slice(0, index);
}

async function listReactWebFiles(repoRoot) {
    const root = path.join(repoRoot, REACT_WEB_ROOT);
    if (!await pathExists(root)) {
        return [];
    }

    const files = [];
    async function walk(dir) {
        const entries = await fs.readdir(dir, { withFileTypes: true });
        for (const entry of entries) {
            const fullPath = path.join(dir, entry.name);
            if (entry.isDirectory()) {
                await walk(fullPath);
                continue;
            }
            if (!entry.isFile()) {
                continue;
            }
            if (!REACT_SOURCE_EXTENSIONS.has(path.extname(entry.name))) {
                continue;
            }
            files.push(toPosixPath(path.relative(repoRoot, fullPath)));
        }
    }

    await walk(root);
    return files;
}

function stripJsComments(source) {
    return source
        .replace(/\/\*[\s\S]*?\*\//g, '')
        .replace(/(^|[^:])\/\/[^\n]*/g, '$1');
}

const REACT_IMPORT_SPECIFIER_PATTERNS = [
    /\bimport\s+(?:type\s+)?(?:[^'"]*?\s+from\s+)?['"]([^'"]+)['"]/g,
    /\bexport\s+(?:type\s+)?[^'"]*?\s+from\s+['"]([^'"]+)['"]/g,
    /\bimport\s*\(\s*['"]([^'"]+)['"]\s*\)/g,
];

function regexModuleSpecifiers(source) {
    const specifiers = [];
    const stripped = stripJsComments(source);
    for (const pattern of REACT_IMPORT_SPECIFIER_PATTERNS) {
        pattern.lastIndex = 0;
        let match;
        while ((match = pattern.exec(stripped)) !== null) {
            specifiers.push(match[1]);
        }
    }
    return specifiers;
}

function extractReactModuleSpecifiers(text) {
    return regexModuleSpecifiers(text);
}

function resolveReactWebSpecifier(importerPosixPath, specifier) {
    if (!specifier || specifier.startsWith('node:')) {
        return null;
    }
    if (specifier.startsWith('@/')) {
        return path.posix.normalize(`${REACT_WEB_ROOT}/${specifier.slice(2)}`);
    }
    if (specifier.startsWith('/')) {
        return path.posix.normalize(specifier.slice(1));
    }
    if (!isFilePathImport(specifier)) {
        return null;
    }
    const importerDir = path.posix.dirname(importerPosixPath);
    return path.posix.normalize(path.posix.join(importerDir, specifier));
}

function packageNameOfSpecifier(specifier) {
    if (!specifier || specifier.startsWith('.') || specifier.startsWith('/') || specifier.startsWith('@/') || specifier.startsWith('node:')) {
        return null;
    }
    if (specifier.startsWith('@')) {
        const parts = specifier.split('/');
        return parts.length >= 2 ? `${parts[0]}/${parts[1]}` : specifier;
    }
    return specifier.split('/')[0];
}

function isReactWebFetchAllowed(posixRepoRelativePath) {
    if (posixRepoRelativePath.startsWith(`${REACT_WEB_ROOT}/shared/api/`)) {
        return true;
    }
    const base = path.posix.basename(posixRepoRelativePath);
    return base === 'api.ts' || base === 'api.tsx';
}

async function checkReactWebGuardrails(repoRoot) {
    const errors = [];
    const softWarnings = [];
    const files = await listReactWebFiles(repoRoot);

    for (const relPath of files) {
        if (isReactWebGeneratedFile(relPath)) {
            continue;
        }
        const isTest = isReactWebTestFile(relPath);
        const fullPath = path.join(repoRoot, relPath);
        const text = await readTextFile(fullPath);

        if (!isTest) {
            const lineCount = countLines(text);
            if (lineCount > REACT_MAX_FILE_LINES) {
                softWarnings.push(`${relPath}: ${lineCount} lines (>${REACT_MAX_FILE_LINES}L)`);
            }
        }

        if (isTest) {
            continue;
        }

        const importerLayer = reactWebLayerOf(relPath);
        const specifiers = extractReactModuleSpecifiers(text);

        for (const specifier of specifiers) {
            const packageName = packageNameOfSpecifier(specifier);
            if (packageName && REACT_FORBIDDEN_ENGINE_PACKAGES.has(packageName)) {
                errors.push(`${relPath}: forbidden backend-engine package import '${specifier}' (markdown/sanitising runs in Rust)`);
                continue;
            }

            const resolved = resolveReactWebSpecifier(relPath, specifier);
            if (!resolved || !resolved.startsWith(`${REACT_WEB_ROOT}/`)) {
                continue;
            }

            const targetLayer = reactWebLayerOf(resolved);
            if (!importerLayer || !targetLayer) {
                continue;
            }

            const importerRank = REACT_LAYER_RANK.get(importerLayer);
            const targetRank = REACT_LAYER_RANK.get(targetLayer);
            if (importerRank === undefined || targetRank === undefined) {
                continue;
            }

            if (targetRank < importerRank) {
                errors.push(`${relPath}: FSD layer direction violation: ${importerLayer} must not import ${targetLayer} ('${specifier}')`);
            }

            if (importerLayer === 'features' && targetLayer === 'features') {
                const importerFeature = reactWebSubFolderOf(relPath, 'features');
                const targetFeature = reactWebSubFolderOf(resolved, 'features');
                if (importerFeature && targetFeature && importerFeature !== targetFeature) {
                    errors.push(`${relPath}: cross-feature import from '${importerFeature}' to '${targetFeature}' ('${specifier}')`);
                }
            }
        }

        if (!isReactWebFetchAllowed(relPath) && REACT_FETCH_PATTERN.test(stripJsComments(text))) {
            errors.push(`${relPath}: direct fetch/API call outside api.ts or shared/api/`);
        }
    }

    return { errors, softWarnings };
}

async function main() {
    const args = parseArgs(process.argv.slice(2));
    if (args.help) {
        console.log('Usage: node scripts/check-frontend-guardrails.mjs');
        return;
    }

    const webRoot = path.join(REPO_ROOT, REACT_WEB_ROOT);
    if (!await pathExists(webRoot)) {
        console.log(`[guardrails] ${REACT_WEB_ROOT} not found; nothing to check`);
        return;
    }

    const { errors, softWarnings } = await checkReactWebGuardrails(REPO_ROOT);

    if (softWarnings.length > 0) {
        console.log(`[guardrails:soft-warn] ${softWarnings.length} file(s) exceed ${REACT_MAX_FILE_LINES} lines (non-blocking):`);
        for (const warning of softWarnings) {
            console.log(`[guardrails:soft-warn]   ${warning}`);
        }
    }

    if (errors.length > 0) {
        console.error(`[guardrails] FAILED\n${errors.join('\n')}`);
        process.exitCode = 1;
        return;
    }

    console.log(`[guardrails] clean (${REACT_WEB_ROOT} React FSD boundaries)`);
}

main().catch((error) => {
    console.error(`[guardrails] ${error?.stack || error}`);
    process.exitCode = 1;
});
