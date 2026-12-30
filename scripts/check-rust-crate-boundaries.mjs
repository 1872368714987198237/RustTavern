import fs from 'node:fs/promises';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const RUST_CRATES_ROOT = path.join(REPO_ROOT, 'crates');
const HOST_CRATE_ROOT = path.join(RUST_CRATES_ROOT, 'rusttavern');
const HOST_SRC_ROOT = path.join(HOST_CRATE_ROOT, 'src');
const API_DIR = path.join(HOST_SRC_ROOT, 'server', 'api');
const WORKSPACE_MANIFEST = path.join(REPO_ROOT, 'Cargo.toml');
const DEPENDENCY_TREE_CHECKS = [
    ['no-default-features', ['--no-default-features']],
    ['all-features/all-targets', ['--all-features', '--target', 'all', '-e', 'normal,build,dev']],
];

// Soft-constraint telemetry thresholds (never fail the build on their own).
const API_LINES_INFO = 500;
const API_LINES_STRONG = 800;
const RUST_LINES_NOTICE = 700;
const RUST_LINES_STRONG = 1000;
const DIRECT_FS_IO_PATTERN = /\b(?:std|tokio)::fs::/;

const DOMAIN_FORBIDDEN_PACKAGES = new Set([
    'async-trait',
    'axum',
    'image',
    'miktik',
    'reqwest',
    'tar',
    'rusttavern',
    'tokio',
    'zip',
]);

const DOMAIN_FORBIDDEN_SOURCE_PATTERNS = [
    ['main crate domain path', /\bcrate::domain::/],
    ['repository path', /\bcrate::repositories::/],
    ['async-trait', /\basync_trait\b/],
    ['axum', /\baxum::/],
    ['image', /\bimage::/],
    ['miktik', /\bmiktik::/],
    ['reqwest', /\breqwest::/],
    ['tokio', /\btokio::/],
    ['filesystem IO', /\bstd::fs::/],
    ['network IO', /\bstd::net::/],
];

const CONTRACTS_FORBIDDEN_PACKAGES = new Set([
    'async-trait',
    'axum',
    'image',
    'miktik',
    'reqwest',
    'tar',
    'rusttavern',
    'tokio',
    'tt-ports',
    'zip',
]);

const CONTRACTS_FORBIDDEN_SOURCE_PATTERNS = [
    ['async-trait', /\basync_trait\b/],
    ['axum', /\baxum::/],
    ['image', /\bimage::/],
    ['miktik', /\bmiktik::/],
    ['reqwest', /\breqwest::/],
    ['tokio', /\btokio::/],
    ['tt-ports', /\btt_ports::/],
    ['filesystem IO', /\bstd::fs::/],
    ['network IO', /\bstd::net::/],
];

const PORTS_FORBIDDEN_PACKAGES = new Set([
    'axum',
    'image',
    'miktik',
    'reqwest',
    'tar',
    'rusttavern',
    'zip',
]);

const PORTS_FORBIDDEN_SOURCE_PATTERNS = [
    ['axum', /\baxum::/],
    ['image', /\bimage::/],
    ['miktik', /\bmiktik::/],
    ['reqwest', /\breqwest::/],
    ['filesystem IO', /\bstd::fs::/],
    ['network IO', /\bstd::net::/],
];

const APPLICATION_FORBIDDEN_PACKAGES = new Set([
    'async-compression',
    'axum',
    'image',
    'miktik',
    'qrcode',
    'reqwest',
    'tar',
    'rusttavern',
    'tokio-tungstenite',
    'tt-adapter-http',
    'tt-adapter-media',
    'tt-adapter-provider-http',
    'tt-adapter-render',
    'tt-adapter-storage-core',
    'tt-adapter-storage-userdata',
    'tt-adapter-tokenization',
    'yup-oauth2',
    'zip',
]);

const APPLICATION_FORBIDDEN_SOURCE_PATTERNS = [
    ['domain facade path', /\bcrate::domain::/],
    ['app host path', /\bcrate::app::/],
    ['infrastructure path', /\bcrate::infrastructure::/],
    ['presentation path', /\bcrate::presentation::/],
    ['platform path', /\bcrate::platform::/],
    ['axum', /\baxum::/],
    ['image', /\bimage::/],
    ['miktik', /\bmiktik::/],
    ['qrcode', /\bqrcode::/],
    ['reqwest', /\breqwest::/],
    ['tar', /\btar::/],
    ['tt-adapter-http', /\btt_adapter_http::/],
    ['tt-adapter-media', /\btt_adapter_media::/],
    ['tt-adapter-provider-http', /\btt_adapter_provider_http::/],
    ['tt-adapter-render', /\btt_adapter_render::/],
    ['tt-adapter-storage-core', /\btt_adapter_storage_core::/],
    ['tt-adapter-storage-userdata', /\btt_adapter_storage_userdata::/],
    ['tt-adapter-tokenization', /\btt_adapter_tokenization::/],
    ['main crate', /\brusttavern(_lib)?::/],
    ['provider oauth client', /\byup_oauth2::/],
    ['concrete hyper client', /\bhyper_util::/],
    ['concrete rustls client', /\brustls::/],
    ['tls root store', /\bwebpki_roots::/],
    ['tokio-tungstenite', /\btokio_tungstenite::/],
    ['sys-locale', /\bsys_locale::/],
    ['icu collator', /\bicu_collator::/],
    ['icu locale', /\bicu_locale_core::/],
    ['zip', /\bzip::/],
];

const ADAPTER_HTTP_FORBIDDEN_PACKAGES = new Set([
    'axum',
    'image',
    'miktik',
    'tar',
    'rusttavern',
    'tt-adapter-storage-userdata',
    'tt-application',
    'zip',
]);

const ADAPTER_FORBIDDEN_SOURCE_PATTERNS = [
    ['application path', /\bcrate::application::/],
    ['app host path', /\bcrate::app::/],
    ['infrastructure path', /\bcrate::infrastructure::/],
    ['presentation path', /\bcrate::presentation::/],
    ['tt-application', /\btt_application::/],
    ['main crate', /\brusttavern(_lib)?::/],
];

const ADAPTER_TOKENIZATION_FORBIDDEN_PACKAGES = new Set([
    'axum',
    'image',
    'tar',
    'rusttavern',
    'tt-adapter-storage-userdata',
    'tt-application',
    'zip',
]);

const ADAPTER_TOKENIZATION_FORBIDDEN_SOURCE_PATTERNS = [
    ...ADAPTER_FORBIDDEN_SOURCE_PATTERNS,
    ['axum', /\baxum::/],
    ['image', /\bimage::/],
    ['reqwest', /\breqwest::/],
    ['tt-adapter-storage-userdata', /\btt_adapter_storage_userdata::/],
    ['zip', /\bzip::/],
];

const ADAPTER_PROVIDER_HTTP_FORBIDDEN_PACKAGES = new Set([
    'axum',
    'image',
    'miktik',
    'qrcode',
    'tar',
    'rusttavern',
    'tt-adapter-storage-userdata',
    'tt-adapter-tokenization',
    'tt-application',
    'zip',
]);

const ADAPTER_PROVIDER_HTTP_FORBIDDEN_SOURCE_PATTERNS = [
    ...ADAPTER_FORBIDDEN_SOURCE_PATTERNS,
    ['axum', /\baxum::/],
    ['image', /\bimage::/],
    ['miktik', /\bmiktik::/],
    ['qrcode', /\bqrcode::/],
    ['tt-adapter-storage-userdata', /\btt_adapter_storage_userdata::/],
    ['tt-adapter-tokenization', /\btt_adapter_tokenization::/],
    ['zip', /\bzip::/],
];

// Markdown and HTML sanitising: library adapters behind a port, nothing else.
const ADAPTER_RENDER_FORBIDDEN_PACKAGES = new Set([
    'axum',
    'image',
    'reqwest',
    'rusttavern',
    'tt-adapter-storage-userdata',
    'tt-application',
    'zip',
]);

const ADAPTER_RENDER_FORBIDDEN_SOURCE_PATTERNS = [
    ...ADAPTER_FORBIDDEN_SOURCE_PATTERNS,
    ['axum', /\baxum::/],
    ['image', /\bimage::/],
    ['reqwest', /\breqwest::/],
    ['tt-adapter-storage-userdata', /\btt_adapter_storage_userdata::/],
    ['zip', /\bzip::/],
];

const ADAPTER_STORAGE_CORE_FORBIDDEN_PACKAGES = new Set([
    'axum',
    'image',
    'mime_guess',
    'miktik',
    'qrcode',
    'reqwest',
    'tar',
    'rusttavern',
    'tt-adapter-http',
    'tt-adapter-provider-http',
    'tt-adapter-storage-userdata',
    'tt-adapter-tokenization',
    'tt-application',
    'zip',
]);

const ADAPTER_STORAGE_CORE_FORBIDDEN_SOURCE_PATTERNS = [
    ...ADAPTER_FORBIDDEN_SOURCE_PATTERNS,
    ['axum', /\baxum::/],
    ['image', /\bimage::/],
    ['mime_guess', /\bmime_guess::/],
    ['miktik', /\bmiktik::/],
    ['qrcode', /\bqrcode::/],
    ['reqwest', /\breqwest::/],
    ['tar', /\btar::/],
    ['tt-adapter-http', /\btt_adapter_http::/],
    ['tt-adapter-provider-http', /\btt_adapter_provider_http::/],
    ['tt-adapter-storage-userdata', /\btt_adapter_storage_userdata::/],
    ['tt-adapter-tokenization', /\btt_adapter_tokenization::/],
    ['zip', /\bzip::/],
    ['network IO', /\bstd::net::/],
];

const ADAPTER_STORAGE_USERDATA_FORBIDDEN_PACKAGES = new Set([
    'axum',
    'miktik',
    'qrcode',
    'reqwest',
    'tar',
    'rusttavern',
    'tt-adapter-http',
    'tt-adapter-media',
    'tt-adapter-provider-http',
    'tt-adapter-tokenization',
    'tt-application',
]);

const ADAPTER_STORAGE_USERDATA_FORBIDDEN_SOURCE_PATTERNS = [
    ...ADAPTER_FORBIDDEN_SOURCE_PATTERNS,
    ['axum', /\baxum::/],
    ['miktik', /\bmiktik::/],
    ['qrcode', /\bqrcode::/],
    ['reqwest', /\breqwest::/],
    ['tar', /\btar::/],
    ['tt-adapter-http', /\btt_adapter_http::/],
    ['tt-adapter-media', /\btt_adapter_media::/],
    ['tt-adapter-provider-http', /\btt_adapter_provider_http::/],
    ['tt-adapter-tokenization', /\btt_adapter_tokenization::/],
    ['network IO', /\bstd::net::/],
];

const ADAPTER_MEDIA_FORBIDDEN_PACKAGES = new Set([
    'axum',
    'miktik',
    'qrcode',
    'reqwest',
    'tar',
    'rusttavern',
    'tt-adapter-http',
    'tt-adapter-provider-http',
    'tt-adapter-storage-userdata',
    'tt-adapter-tokenization',
    'tt-application',
    'zip',
]);

const ADAPTER_MEDIA_FORBIDDEN_SOURCE_PATTERNS = [
    ...ADAPTER_FORBIDDEN_SOURCE_PATTERNS,
    ['axum', /\baxum::/],
    ['miktik', /\bmiktik::/],
    ['qrcode', /\bqrcode::/],
    ['reqwest', /\breqwest::/],
    ['tar', /\btar::/],
    ['tt-adapter-http', /\btt_adapter_http::/],
    ['tt-adapter-provider-http', /\btt_adapter_provider_http::/],
    ['tt-adapter-storage-userdata', /\btt_adapter_storage_userdata::/],
    ['tt-adapter-tokenization', /\btt_adapter_tokenization::/],
    ['zip', /\bzip::/],
    ['network IO', /\bstd::net::/],
];

const CRATES = [
    crateConfig('tt-domain', DOMAIN_FORBIDDEN_PACKAGES, DOMAIN_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-contracts', CONTRACTS_FORBIDDEN_PACKAGES, CONTRACTS_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-ports', PORTS_FORBIDDEN_PACKAGES, PORTS_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-application', APPLICATION_FORBIDDEN_PACKAGES, APPLICATION_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-adapter-http', ADAPTER_HTTP_FORBIDDEN_PACKAGES, ADAPTER_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-adapter-tokenization', ADAPTER_TOKENIZATION_FORBIDDEN_PACKAGES, ADAPTER_TOKENIZATION_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-adapter-provider-http', ADAPTER_PROVIDER_HTTP_FORBIDDEN_PACKAGES, ADAPTER_PROVIDER_HTTP_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-adapter-render', ADAPTER_RENDER_FORBIDDEN_PACKAGES, ADAPTER_RENDER_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-adapter-storage-core', ADAPTER_STORAGE_CORE_FORBIDDEN_PACKAGES, ADAPTER_STORAGE_CORE_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-adapter-storage-userdata', ADAPTER_STORAGE_USERDATA_FORBIDDEN_PACKAGES, ADAPTER_STORAGE_USERDATA_FORBIDDEN_SOURCE_PATTERNS),
    crateConfig('tt-adapter-media', ADAPTER_MEDIA_FORBIDDEN_PACKAGES, ADAPTER_MEDIA_FORBIDDEN_SOURCE_PATTERNS),
];

const MAIN_CRATE_SOURCE_RULES = [
    sourceRule('main crate removed layer shims', HOST_SRC_ROOT, [
        ['domain module declaration', /^\s*(pub\s+)?mod\s+domain\s*;/],
        ['domain shim path', /\bcrate::domain::/],
        ['application module declaration', /^\s*(pub\s+)?mod\s+application\s*;/],
        ['application shim path', /\bcrate::application::/],
    ]),
    sourceRule('infrastructure', path.join(HOST_SRC_ROOT, 'infrastructure'), [
        ['tt-application crate', /\btt_application::/],
    ]),
    sourceRule('app composition', path.join(HOST_SRC_ROOT, 'app', 'composition'), [
        ['repository facade', /\bcrate::domain::repositories::/],
        ['sync contract facade', /\bcrate::domain::models::sync(_automation)?::/],
    ]),
    sourceRule('application provider auth boundary', path.join(REPO_ROOT, 'crates', 'tt-application', 'src'), [
        ['provider oauth client', /\byup_oauth2::/],
        ['concrete hyper client', /\bhyper_util::/],
        ['concrete rustls client', /\brustls::/],
        ['tls root store', /\bwebpki_roots::/],
    ]),
];

function crateConfig(name, forbiddenPackages, forbiddenSourcePatterns) {
    const root = path.join(RUST_CRATES_ROOT, name);
    return {
        name,
        root,
        src: path.join(root, 'src'),
        manifest: path.join(root, 'Cargo.toml'),
        forbiddenPackages,
        forbiddenSourcePatterns,
    };
}

function sourceRule(name, root, forbiddenSourcePatterns) {
    return {
        name,
        root,
        forbiddenSourcePatterns,
    };
}

function toPosixPath(value) {
    return String(value).replace(/\\/g, '/');
}

function parseCargoManifestDependencies(manifestText) {
    const dependencies = [];
    const lines = manifestText.split(/\r?\n/);
    let currentKind = null;
    let currentTarget = null;

    for (const rawLine of lines) {
        const line = rawLine.replace(/#.*$/, '').trim();
        if (!line) continue;

        const sectionMatch = line.match(/^\[([^\]]+)\]$/);
        if (sectionMatch) {
            const header = sectionMatch[1].trim();
            if (header === 'dependencies') {
                currentKind = null;
                currentTarget = null;
            } else if (header === 'dev-dependencies') {
                currentKind = 'dev';
                currentTarget = null;
            } else if (header === 'build-dependencies') {
                currentKind = 'build';
                currentTarget = null;
            } else {
                const targetMatch = header.match(/^target\.(.+)\.(dependencies|dev-dependencies|build-dependencies)$/);
                if (targetMatch) {
                    currentTarget = targetMatch[1];
                    currentKind = targetMatch[2] === 'dependencies'
                        ? null
                        : targetMatch[2].replace('-dependencies', '');
                } else {
                    currentKind = '__skip__';
                    currentTarget = null;
                }
            }
            continue;
        }

        if (currentKind === '__skip__') continue;
        const depMatch = line.match(/^([A-Za-z0-9_-]+)\s*=\s*(.+)$/);
        if (!depMatch) continue;

        const key = depMatch[1];
        const rhs = depMatch[2];
        const packageMatch = rhs.match(/\bpackage\s*=\s*"([^"]+)"/);
        const name = packageMatch ? packageMatch[1] : key;
        const optional = /\boptional\s*=\s*true\b/.test(rhs);
        dependencies.push({
            name,
            kind: currentKind,
            optional,
            target: currentTarget,
        });
    }

    return dependencies;
}

async function loadWorkspaceMetadataFromToml() {
    const packages = [];
    for (const config of CRATES) {
        const text = await fs.readFile(config.manifest, 'utf8');
        packages.push({
            name: config.name,
            dependencies: parseCargoManifestDependencies(text),
        });
    }
    return { packages };
}

function loadWorkspaceMetadata() {
    const result = spawnSync('cargo', [
        'metadata',
        '--manifest-path',
        WORKSPACE_MANIFEST,
        '--no-deps',
        '--format-version',
        '1',
    ], {
        cwd: REPO_ROOT,
        encoding: 'utf8',
    });

    if (result.error?.code === 'ENOENT') {
        const err = new Error('cargo executable not found');
        err.code = 'ENOENT';
        throw err;
    }

    if (result.status !== 0) {
        throw new Error(`cargo metadata failed:\n${result.stderr || result.stdout || result.error?.message}`);
    }

    return JSON.parse(result.stdout);
}

async function listFiles(dir) {
    const entries = await fs.readdir(dir, { withFileTypes: true });
    const files = [];

    for (const entry of entries) {
        const fullPath = path.join(dir, entry.name);
        if (entry.isDirectory()) {
            files.push(...await listFiles(fullPath));
            continue;
        }
        if (entry.isFile()) {
            files.push(fullPath);
        }
    }

    return files;
}

async function fileExists(filePath) {
    try {
        await fs.access(filePath);
        return true;
    } catch {
        return false;
    }
}

async function crateFiles(config) {
    const files = [
        ...(await listFiles(config.src)).filter((file) => file.endsWith('.rs')),
        config.manifest,
    ];
    const buildScript = path.join(config.root, 'build.rs');
    if (await fileExists(buildScript)) {
        files.push(buildScript);
    }
    return files;
}

async function sourceRuleFiles(config) {
    return (await listFiles(config.root)).filter((file) => file.endsWith('.rs'));
}

async function checkSourceBoundaries(config) {
    const violations = [];

    for (const filePath of await crateFiles(config)) {
        const relPath = toPosixPath(path.relative(REPO_ROOT, filePath));
        const text = await fs.readFile(filePath, 'utf8');
        const lines = text.split(/\r?\n/);
        lines.forEach((line, index) => {
            for (const [kind, pattern] of config.forbiddenSourcePatterns) {
                if (pattern.test(line)) {
                    violations.push(`${relPath}:${index + 1}: ${config.name} ${kind}: ${line.trim()}`);
                }
            }
        });
    }

    return violations;
}

async function checkMainCrateSourceRule(config) {
    const violations = [];

    for (const filePath of await sourceRuleFiles(config)) {
        const relPath = toPosixPath(path.relative(REPO_ROOT, filePath));
        const text = await fs.readFile(filePath, 'utf8');
        const lines = text.split(/\r?\n/);
        lines.forEach((line, index) => {
            for (const [kind, pattern] of config.forbiddenSourcePatterns) {
                if (pattern.test(line)) {
                    violations.push(`${relPath}:${index + 1}: ${config.name} ${kind}: ${line.trim()}`);
                }
            }
        });
    }

    return violations;
}

function checkDependencyTree(config) {
    const violations = [];

    for (const [label, featureArgs] of DEPENDENCY_TREE_CHECKS) {
        const result = spawnSync('cargo', [
            'tree',
            '--manifest-path',
            WORKSPACE_MANIFEST,
            '-p',
            config.name,
            ...featureArgs,
            '--prefix',
            'none',
        ], {
            cwd: REPO_ROOT,
            encoding: 'utf8',
        });

        if (result.status !== 0) {
            violations.push(`${config.name} cargo tree (${label}) failed:\n${result.stderr || result.stdout}`);
            continue;
        }

        const packages = new Set(
            result.stdout
                .split(/\r?\n/)
                .map((line) => line.trim().split(/\s+/)[0])
                .filter(Boolean),
        );

        for (const name of config.forbiddenPackages) {
            if (packages.has(name)) {
                violations.push(`${config.name} ${label} dependency tree includes forbidden package: ${name}`);
            }
        }
    }

    return violations;
}

function checkDirectDependencies(config, metadata) {
    const rustPackage = metadata.packages.find((entry) => entry.name === config.name);
    if (!rustPackage) {
        return [`${config.name} package missing from cargo metadata`];
    }

    return rustPackage.dependencies
        .filter((dependency) => config.forbiddenPackages.has(dependency.name))
        .map((dependency) => {
            const qualifiers = [
                dependency.kind,
                dependency.optional ? 'optional' : null,
                dependency.target,
            ].filter(Boolean);
            const suffix = qualifiers.length > 0 ? ` (${qualifiers.join(', ')})` : '';
            return `${config.name} Cargo.toml declares forbidden dependency: ${dependency.name}${suffix}`;
        });
}

function countChar(line, ch) {
    let count = 0;
    for (const current of line) {
        if (current === ch) {
            count += 1;
        }
    }
    return count;
}

// Split a Rust source into lines that live outside `#[cfg(test)]` blocks.
function splitNonTestLines(text) {
    const lines = text.split(/\r?\n/);
    const nonTest = [];
    let inTest = false;
    let pendingTest = false;
    let depth = 0;

    for (const line of lines) {
        if (inTest) {
            depth += countChar(line, '{') - countChar(line, '}');
            if (depth <= 0) {
                inTest = false;
                depth = 0;
            }
            continue;
        }

        if (pendingTest) {
            const opens = countChar(line, '{');
            const closes = countChar(line, '}');
            if (opens > 0) {
                depth = opens - closes;
                inTest = depth > 0;
                pendingTest = false;
            }
            continue;
        }

        if (/#\[cfg\(test\)\]/.test(line)) {
            const rest = line.replace(/#\[cfg\(test\)\]/g, '');
            const opens = countChar(rest, '{');
            const closes = countChar(rest, '}');
            if (opens > 0) {
                depth = opens - closes;
                inTest = depth > 0;
            } else {
                pendingTest = true;
            }
            continue;
        }

        nonTest.push(line);
    }

    return nonTest;
}

function isExcludedRustTestFile(relPath) {
    const segments = relPath.split('/');
    if (segments.includes('tests')) {
        return true;
    }
    return path.posix.basename(relPath) === 'tests.rs';
}

async function collectSoftTelemetry({ strictApiIo, violations }) {
    const messages = [];

    // 1. Thin-handler telemetry & direct FS IO guardrail for server/api/**/*.rs (excluding tests & bindings.rs).
    let apiFiles = [];
    try {
        apiFiles = (await listFiles(API_DIR)).filter((file) => {
            if (!file.endsWith('.rs')) return false;
            const rel = toPosixPath(path.relative(REPO_ROOT, file));
            if (isExcludedRustTestFile(rel)) return false;
            return path.posix.basename(rel) !== 'bindings.rs';
        });
    } catch (error) {
        if (error.code !== 'ENOENT') {
            throw error;
        }
    }

    for (const filePath of apiFiles) {
        const relPath = toPosixPath(path.relative(REPO_ROOT, filePath));
        const text = await fs.readFile(filePath, 'utf8');
        const nonTestLines = splitNonTestLines(text);
        const lineCount = nonTestLines.length;

        if (lineCount > API_LINES_STRONG) {
            messages.push(`[soft-warning] ${relPath}: ${lineCount} non-test lines (>${API_LINES_STRONG}L strong warning; thin HTTP handler limit is ${API_LINES_INFO}L)`);
        } else if (lineCount > API_LINES_INFO) {
            messages.push(`[soft-warning] ${relPath}: ${lineCount} non-test lines (>${API_LINES_INFO}L info; keep server/api handlers thin)`);
        }

        let fsIoCount = 0;
        const fsIoLines = [];
        nonTestLines.forEach((line, index) => {
            if (DIRECT_FS_IO_PATTERN.test(line)) {
                fsIoCount += 1;
                fsIoLines.push(index + 1);
            }
        });

        if (fsIoCount > 0) {
            const detail = `direct std::fs::/tokio::fs:: usage outside #[cfg(test)]: ${fsIoCount} occurrence(s)`;
            if (strictApiIo) {
                violations.push(`${relPath}: ${detail}`);
            } else {
                messages.push(`[soft-warning] ${relPath}: ${detail}; move disk IO into tt-application + tt-ports`);
            }
        }
    }

    // 2. General Rust source size telemetry under crates/.
    let rustFiles = [];
    try {
        rustFiles = (await listFiles(RUST_CRATES_ROOT)).filter((file) => file.endsWith('.rs'));
    } catch (error) {
        if (error.code !== 'ENOENT') {
            throw error;
        }
    }

    const apiDirPosix = `${toPosixPath(path.relative(REPO_ROOT, API_DIR))}/`;

    for (const filePath of rustFiles) {
        const relPath = toPosixPath(path.relative(REPO_ROOT, filePath));
        if (isExcludedRustTestFile(relPath)) {
            continue;
        }
        if (relPath.startsWith(apiDirPosix)) {
            continue;
        }

        const text = await fs.readFile(filePath, 'utf8');
        const lineCount = text.split(/\r?\n/).length;
        if (lineCount > RUST_LINES_STRONG) {
            messages.push(`[soft-warning] ${relPath}: ${lineCount} lines (>${RUST_LINES_STRONG}L strong warning; split by domain responsibility)`);
        } else if (lineCount > RUST_LINES_NOTICE) {
            messages.push(`[soft-warning] ${relPath}: ${lineCount} lines (>${RUST_LINES_NOTICE}L notice; consider splitting by domain responsibility)`);
        }
    }

    return messages;
}

async function main() {
    const args = new Set(process.argv.slice(2));
    const requireCargo = args.has('--require-cargo');
    const strictApiIo = !args.has('--allow-api-io');

    let metadata = null;
    let cargoAvailable = true;

    try {
        metadata = loadWorkspaceMetadata();
    } catch (error) {
        if (error?.code === 'ENOENT' && !requireCargo) {
            cargoAvailable = false;
            metadata = await loadWorkspaceMetadataFromToml();
            console.log('[notice] cargo not installed locally; verified direct dependencies via static Cargo.toml fallback (run via colab-verify/CI for transitive cargo tree)');
        } else {
            throw error;
        }
    }

    const violations = [];
    for (const config of CRATES) {
        if (metadata) {
            violations.push(...checkDirectDependencies(config, metadata));
        }
        violations.push(...(await checkSourceBoundaries(config)));
        if (cargoAvailable) {
            violations.push(...checkDependencyTree(config));
        }
    }
    for (const config of MAIN_CRATE_SOURCE_RULES) {
        violations.push(...await checkMainCrateSourceRule(config));
    }

    const softMessages = await collectSoftTelemetry({ strictApiIo, violations });
    if (softMessages.length > 0) {
        console.log(softMessages.join('\n'));
    }

    if (violations.length > 0) {
        console.error(`[rust-crate-boundaries] FAILED\n${violations.join('\n')}`);
        process.exitCode = 1;
        return;
    }

    console.log(`[rust-crate-boundaries] clean (${CRATES.map((config) => config.name).join(', ')})`);
}

main().catch((error) => {
    console.error(`[rust-crate-boundaries] ${error?.stack || error}`);
    process.exitCode = 1;
});
