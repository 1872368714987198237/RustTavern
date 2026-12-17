#!/usr/bin/env node
// Fetches the official, LLM-oriented documentation of the new frontend stack
// (the `llms-full.txt` / `llms.txt` exports the projects themselves publish)
// and splits it into per-page markdown under docs/frontend/handbook/.
//
// Why: Vue sees far less training corpus than React, so an AI assistant is
// noticeably worse at "writing Vue from memory". The official LLM export is the
// most compact, authoritative and current statement of recommended idioms; it
// is vendored so that every frontend task can read the relevant pages without
// network access, and so the same version is used across sessions.
//
// Usage:
//   node scripts/frontend-handbook/fetch.mjs            # refresh everything
//   node scripts/frontend-handbook/fetch.mjs vue        # refresh one source
//
// Only node built-ins are used. Network failures abort without writing.
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const OUT_ROOT = path.join(repoRoot, 'docs', 'frontend', 'handbook');
const USER_AGENT = 'RustTavern-frontend-handbook/1.0 (+https://github.com/1872368714987198237/RustTavern)';
const CONCURRENCY = 6;

// Sources published as one big `llms-full.txt` made of `---\nurl: …\n---` pages.
const SPLIT_SOURCES = [
    {
        id: 'vue',
        title: 'Vue.js',
        site: 'https://vuejs.org',
        full: 'https://vuejs.org/llms-full.txt',
        index: 'https://vuejs.org/llms.txt',
    },
    {
        id: 'pinia',
        title: 'Pinia',
        site: 'https://pinia.vuejs.org',
        full: 'https://pinia.vuejs.org/llms-full.txt',
        index: 'https://pinia.vuejs.org/llms.txt',
    },
    {
        id: 'vue-router',
        title: 'Vue Router',
        site: 'https://router.vuejs.org',
        full: 'https://router.vuejs.org/llms-full.txt',
        index: 'https://router.vuejs.org/llms.txt',
    },
    {
        id: 'vite',
        title: 'Vite',
        site: 'https://vite.dev',
        full: 'https://vite.dev/llms-full.txt',
        index: 'https://vite.dev/llms.txt',
    },
];

// Sources whose `llms.txt` is only a table of contents linking to `.md` pages.
// `pick` decides which linked pages are vendored (the rest is reference material
// for stacks we do not use, or hundreds of pages of config).
const LINKED_SOURCES = [
    {
        id: 'tanstack-virtual',
        title: 'TanStack Virtual',
        site: 'https://tanstack.com/virtual/latest',
        index: 'https://tanstack.com/virtual/latest/llms.txt',
        pick: (pathname) =>
            pathname === '/docs/index.md' ||
            pathname === '/docs/introduction.md' ||
            pathname === '/docs/installation.md' ||
            pathname === '/docs/api/virtualizer.md' ||
            pathname === '/docs/api/virtual-item.md' ||
            pathname.startsWith('/docs/framework/vue/'),
    },
    {
        id: 'unocss',
        title: 'UnoCSS',
        site: 'https://unocss.dev',
        index: 'https://unocss.dev/llms.txt',
        // Guides, the Vite plugin and the config reference. Preset/extractor
        // catalogues are intentionally left out: they are enumerations, not idiom.
        pick: (pathname) =>
            pathname === '/guide.md' ||
            pathname.startsWith('/guide/') ||
            pathname === '/integrations/vite.md' ||
            pathname.startsWith('/config/'),
    },
    {
        id: 'vitest',
        title: 'Vitest',
        site: 'https://vitest.dev',
        index: 'https://vitest.dev/llms.txt',
        // Everything except the 84-page config reference and browser mode.
        dropSections: ['Config Reference', 'Browser Mode'],
    },
];

// `optional` is for pages an index links to that the site no longer serves
// (TanStack's index, for example, lists a few example pages that 404). They
// are reported in the catalog instead of aborting the whole source.
async function fetchText(url, { optional = false } = {}) {
    const response = await fetch(url, { headers: { 'user-agent': USER_AGENT } });
    if (!response.ok) {
        if (optional) {
            return null;
        }
        throw new Error(`GET ${url} -> ${response.status}`);
    }
    return response.text();
}

function splitPages(full) {
    const pages = [];
    const delimiter = /^---\nurl: (\S+)\n---\n/gm;
    let current = null;
    let match;
    while ((match = delimiter.exec(full)) !== null) {
        if (current) {
            current.body = full.slice(current.offset, match.index).trimEnd() + '\n';
            pages.push(current);
        }
        current = { url: match[1], offset: delimiter.lastIndex };
    }
    if (current) {
        current.body = full.slice(current.offset).trimEnd() + '\n';
        pages.push(current);
    }
    return pages;
}

// Links in an `llms.txt` table of contents, with the "### Section" they sit under.
function parseIndexSections(index) {
    const entries = [];
    let section = '';
    for (const line of index.split('\n')) {
        const heading = /^#{2,3}\s+(.+?)\s*$/.exec(line);
        if (heading) {
            section = heading[1];
            continue;
        }
        const link = /^- \[[^\]]*\]\(([^)\s]+)\)/.exec(line);
        if (link) {
            entries.push({ target: link[1], section });
        }
    }
    return entries;
}

function pagePathFor(source, target) {
    const url = new URL(target, source.site);
    const sitePath = new URL(source.site).pathname.replace(/\/$/, '');
    let pathname = url.pathname;
    if (sitePath && pathname.startsWith(sitePath)) {
        pathname = pathname.slice(sitePath.length);
    }
    if (!pathname.endsWith('.md')) {
        return null;
    }
    return pathname;
}

function titleOf(body) {
    const heading = /^#\s+(.+)$/m.exec(body);
    if (!heading) {
        return '';
    }
    return heading[1].replace(/\s*\{#[^}]*\}\s*$/, '').trim();
}

function writeCatalog(source, pages, fetchedOn, unavailable = []) {
    const rows = pages
        .map((page) => `| [${page.path}](${page.path}) | ${page.lines} | ${page.title} |`)
        .join('\n');
    const missing = unavailable.length === 0
        ? ''
        : [
            '',
            'Linked from the index but not served by the site at fetch time:',
            '',
            ...unavailable.map((page) => `- \`${page}\``),
        ].join('\n');
    return [
        `# ${source.title} — handbook catalog`,
        '',
        `Source: <${source.full ?? source.index}> (fetched ${fetchedOn}).`,
        'Generated by `scripts/frontend-handbook/fetch.mjs`; do not edit by hand.',
        '',
        '| Page | Lines | Title |',
        '| --- | --- | --- |',
        rows,
        missing,
        '',
    ].join('\n');
}

async function mapConcurrent(items, worker) {
    const results = new Array(items.length);
    let next = 0;
    async function run() {
        while (next < items.length) {
            const index = next;
            next += 1;
            results[index] = await worker(items[index], index);
        }
    }
    await Promise.all(Array.from({ length: Math.min(CONCURRENCY, items.length) }, run));
    return results;
}

async function syncSplitSource(source, fetchedOn) {
    const full = await fetchText(source.full);
    const index = await fetchText(source.index);
    const pages = splitPages(full);
    if (pages.length === 0) {
        throw new Error(`${source.id}: no pages recognised in ${source.full}`);
    }
    const outDir = path.join(OUT_ROOT, source.id);
    await rm(outDir, { recursive: true, force: true });
    const written = [];
    for (const page of pages) {
        const relative = page.url.replace(/^\//, '');
        await mkdir(path.dirname(path.join(outDir, relative)), { recursive: true });
        await writeFile(path.join(outDir, relative), page.body);
        written.push({ path: relative, lines: page.body.split('\n').length, title: titleOf(page.body) });
    }
    await writeFile(path.join(outDir, 'llms.txt'), index);
    await writeFile(path.join(outDir, 'CATALOG.md'), writeCatalog(source, written, fetchedOn));
    return written.length;
}

async function syncLinkedSource(source, fetchedOn) {
    const index = await fetchText(source.index);
    let entries = parseIndexSections(index).map((entry) => ({
        ...entry,
        pathname: pagePathFor(source, entry.target),
    }));
    entries = entries.filter((entry) => entry.pathname !== null);
    const before = entries.length;
    if (source.dropSections) {
        entries = entries.filter((entry) => !source.dropSections.includes(entry.section));
    }
    if (source.pick) {
        entries = entries.filter((entry) => source.pick(entry.pathname));
    }
    if (entries.length === 0) {
        throw new Error(`${source.id}: the index yielded no pages (${before} links seen)`);
    }
    const unique = new Map();
    for (const entry of entries) {
        unique.set(entry.pathname, entry);
    }
    const fetched = await mapConcurrent([...unique.values()], async (entry) => {
        const body = await fetchText(new URL(entry.target, source.site), { optional: true });
        return { path: entry.pathname.slice(1), body, section: entry.section };
    });
    const outDir = path.join(OUT_ROOT, source.id);
    await rm(outDir, { recursive: true, force: true });
    const written = [];
    const unavailable = [];
    for (const page of fetched) {
        if (page.body === null) {
            unavailable.push(page.path);
            continue;
        }
        await mkdir(path.dirname(path.join(outDir, page.path)), { recursive: true });
        await writeFile(path.join(outDir, page.path), page.body.endsWith('\n') ? page.body : page.body + '\n');
        written.push({ path: page.path, lines: page.body.split('\n').length, title: titleOf(page.body) });
    }
    await writeFile(path.join(outDir, 'llms.txt'), index);
    await writeFile(path.join(outDir, 'CATALOG.md'), writeCatalog(source, written, fetchedOn, unavailable));
    return `${written.length} of ${before} indexed pages${unavailable.length ? ` (${unavailable.length} unavailable)` : ''}`;
}

async function main() {
    const only = process.argv[2];
    const fetchedOn = new Date().toISOString().slice(0, 10);
    const sources = [...SPLIT_SOURCES, ...LINKED_SOURCES];
    if (only && !sources.some((source) => source.id === only)) {
        throw new Error(`unknown source "${only}"; known: ${sources.map((source) => source.id).join(', ')}`);
    }
    for (const source of sources) {
        if (only && source.id !== only) {
            continue;
        }
        const summary = SPLIT_SOURCES.includes(source)
            ? `${await syncSplitSource(source, fetchedOn)} pages`
            : await syncLinkedSource(source, fetchedOn);
        console.log(`[handbook] ${source.id}: ${summary}`);
    }
}

await main();
