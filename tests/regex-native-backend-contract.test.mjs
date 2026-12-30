import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

test('native regex DTO remains an execution payload, not SillyTavern extension state', async () => {
    const source = await readFile(path.join(REPO_ROOT, 'crates', 'tt-application', 'src', 'dto', 'native_regex_dto.rs'), 'utf8');

    assert.doesNotMatch(source, /\bpub\s+disabled\b/);
});
