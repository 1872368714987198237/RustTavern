import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SRC_ROOT = path.join(REPO_ROOT, 'crates', 'rusttavern', 'src');
const APPLICATION_SRC_ROOT = path.join(REPO_ROOT, 'crates', 'tt-application', 'src');
const SCAN_ROOTS = [SRC_ROOT, APPLICATION_SRC_ROOT];

function toPosixPath(value) {
    return String(value).replace(/\\/g, '/');
}

async function listRustFiles(dir) {
    const entries = await fs.readdir(dir, { withFileTypes: true });
    const files = [];

    for (const entry of entries) {
        const fullPath = path.join(dir, entry.name);
        if (entry.isDirectory()) {
            files.push(...await listRustFiles(fullPath));
            continue;
        }
        if (entry.isFile() && entry.name.endsWith('.rs')) {
            files.push(fullPath);
        }
    }

    return files;
}

function collectLineViolations(relPath, line, lineNumber) {
    const violations = [];
    const stripped = line.trim();

    if (stripped.includes('crate::infrastructure::logging::logger')) {
        violations.push('logger facade import');
    }
    if (/logger::(debug|info|warn|error)\s*\(/.test(stripped)) {
        violations.push('logger facade call');
    }
    if (
        relPath.startsWith('crates/tt-application/src/')
        && stripped.includes('crate::infrastructure::logging')
    ) {
        violations.push('application -> infrastructure logging');
    }
    if (relPath.startsWith('crates/rusttavern/src/presentation/') && stripped.includes('crate::infrastructure::logging')) {
        violations.push('presentation -> infrastructure logging');
    }
    if (relPath === 'crates/rusttavern/src/presentation/commands/dev_logging_commands.rs' && stripped.includes('crate::infrastructure::')) {
        violations.push('dev_logging_commands -> infrastructure');
    }
    if (relPath === 'crates/rusttavern/src/presentation/commands/settings_commands.rs' && stripped.includes('LlmApiLogStore')) {
        violations.push('settings_commands -> LlmApiLogStore');
    }

    return violations.map((kind) => ({ path: relPath, line: lineNumber, kind }));
}

async function main() {
    const violations = [];

    for (const root of SCAN_ROOTS) {
        let files;
        try {
            files = await listRustFiles(root);
        } catch (error) {
            if (error.code === 'ENOENT') {
                continue;
            }
            throw error;
        }

        for (const filePath of files) {
            const relPath = toPosixPath(path.relative(REPO_ROOT, filePath));
            const text = await fs.readFile(filePath, 'utf8');
            const lines = text.split(/\r?\n/);
            lines.forEach((line, index) => {
                for (const violation of collectLineViolations(relPath, line, index + 1)) {
                    violations.push(`${violation.path}:${violation.line}: ${violation.kind}: ${line.trim()}`);
                }
            });
        }
    }

    if (violations.length > 0) {
        console.error(`[logging-boundaries] FAILED\n${violations.join('\n')}`);
        process.exitCode = 1;
        return;
    }

    console.log('[logging-boundaries] clean');
}

main().catch((error) => {
    console.error(`[logging-boundaries] ${error?.stack || error}`);
    process.exitCode = 1;
});
