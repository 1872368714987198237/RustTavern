import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

async function readRepoFile(relativePath) {
    return readFile(path.join(REPO_ROOT, relativePath), 'utf8');
}

test('library shims expose lodash as the SillyTavern underscore ABI', async () => {
    const source = await readRepoFile('src/lib.js');
    const functionStart = source.indexOf('export function initLibraryShims()');
    assert.notEqual(functionStart, -1);

    const functionEnd = source.indexOf('\n}\n\nexport {', functionStart);
    assert.notEqual(functionEnd, -1);

    const functionSource = source.slice(functionStart, functionEnd);
    assert.match(functionSource, /window\._\s*=\s*lodash\s*;/);
    assert.match(functionSource, /ABI explicit/);
});

