#!/usr/bin/env node
// Builds docs/frontend/statusbar-runtime/api-catalog.md from the TypeScript
// type declarations that ship with Tavern-Helper (酒馆助手).
//
// The declarations are the compatibility target of the native status-bar
// runtime. Only names and signatures are extracted; JSDoc prose and examples
// are dropped. Nothing from the extension is copied into this repository.
//
// Usage: node scripts/statusbar-api-catalog.mjs [<extension dir>]
//   default dir: the live install's copy (read only, never modified)
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const defaultDir = path.join(
    process.env.HOME ?? '',
    'tauritavern-termux-arm64/data/default-user/extensions/JS-Slash-Runner',
);
const extDir = process.argv[2] ?? defaultDir;
const typesDir = path.join(extDir, '@types');
const outFile = path.join(repoRoot, 'docs/frontend/statusbar-runtime/api-catalog.md');

let version = 'unknown';
try {
    version = JSON.parse(fs.readFileSync(path.join(extDir, 'manifest.json'), 'utf8')).version ?? version;
} catch {
    // The catalog stays useful without the version.
}

const stripComments = (text) =>
    text
        .replace(/\/\*\*?[\s\S]*?\*\//g, '')
        .replace(/(^|[^:])\/\/.*$/gm, '$1');

const squeeze = (text) => text.replace(/\s+/g, ' ').trim();

const walk = (dir) =>
    fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
        const full = path.join(dir, entry.name);
        return entry.isDirectory() ? walk(full) : full.endsWith('.d.ts') ? [full] : [];
    });

/** Index of the bracket that closes the one at `from`; -1 when unbalanced. */
const matchBalanced = (text, from, open, close) => {
    let depth = 0;
    for (let i = from; i < text.length; i++) {
        if (text[i] === open) depth++;
        else if (text[i] === close && --depth === 0) return i;
    }
    return -1;
};

/** Splits a body into top-level members (separated by `;` or `, outside brackets). */
const topLevels = (body) => {
    const parts = [];
    let depth = 0;
    let current = '';
    for (const ch of body) {
        if ('([{<'.includes(ch)) depth++;
        else if (')]}>)'.includes(ch)) depth = Math.max(0, depth - 1);
        if ((ch === ';' || ch === ',') && depth === 0) {
            parts.push(current);
            current = '';
        } else current += ch;
    }
    if (current.trim()) parts.push(current);
    return parts.map(squeeze);
};

/** `name?: type` / `name(...)` / `name = value` -> `name`; anything else -> undefined. */
const memberName = (part) => {
    const m =
        /^([A-Za-z_$][\w$]*)\??\s*[:(]/.exec(part) ?? /^([A-Za-z_$][\w$]*)\??\s*=/.exec(part);
    return m?.[1];
};

const names = (items) => items.filter(Boolean).map((n) => '`' + n + '`').join(', ');

/** Right-hand side of a `type` alias, read to the terminating `;` at depth 0. */
const readRhs = (raw, from) => {
    let depth = 0;
    let to = from;
    for (; to < raw.length; to++) {
        const ch = raw[to];
        if ('([{<'.includes(ch)) depth++;
        else if (')]}>)'.includes(ch)) depth = Math.max(0, depth - 1);
        else if (ch === ';' && depth === 0) break;
    }
    return raw.slice(from, to);
};

const objectShape = (rhs) => {
    const close = matchBalanced(rhs, 0, '{', '}');
    if (close < 0) return rhs;
    return '{ ' + names(topLevels(rhs.slice(1, close)).map(memberName)) + ' }';
};

const catalog = (file) => {
    const rel = path.relative(typesDir, file).split(path.sep).join('/');
    const raw = stripComments(fs.readFileSync(file, 'utf8'));
    const functions = [];
    const consts = [];
    const blocks = [];
    const types = [];
    const namespaces = [];
    {
        const re = /(?:declare\s+|export\s+)?namespace\s+([A-Za-z_$][\w$]*)\s*\{/g;
        let m;
        while ((m = re.exec(raw))) {
            const end = matchBalanced(raw, m.index + m[0].length - 1, '{', '}');
            if (end > 0) namespaces.push({ name: m[1], from: m.index, to: end });
        }
    }
    const owner = (at) => namespaces.find((n) => at >= n.from && at <= n.to)?.name;
    const qualify = (at, name) => {
        const prefix = owner(at);
        return prefix ? prefix + '.' + name : name;
    };
    {
        const re = /(?:declare\s+|export\s+)?(?:async\s+)?function\s+([A-Za-z_$][\w$]*)/g;
        let m;
        while ((m = re.exec(raw))) {
            const open = raw.indexOf('(', m.index + m[0].length);
            if (open < 0) continue;
            const close = matchBalanced(raw, open, '(', ')');
            if (close < 0) continue;
            const ret = /^\s*:\s*([^;]+);/.exec(raw.slice(close + 1));
            const generic = squeeze(raw.slice(m.index + m[0].length, open));
            functions.push(
                '`' +
                    qualify(m.index, m[1]) +
                    generic +
                    '(' +
                    squeeze(raw.slice(open + 1, close)) +
                    ')' +
                    (ret ? ': ' + squeeze(ret[1]) : '') +
                    '`',
            );
        }
    }
    {
        // `declare const name: Type;` and `declare const name = value;` (Type may be an object literal).
        const re = /(?:declare\s+|export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*([:=])/g;
        let m;
        while ((m = re.exec(raw))) {
            let rhs = squeeze(readRhs(raw, m.index + m[0].length));
            if (rhs.startsWith('{')) rhs = objectShape(rhs);
            rhs = rhs.slice(0, 260);
            consts.push(
                m[2] === ':'
                    ? '`' + qualify(m.index, m[1]) + ': ' + rhs + '`'
                    : '`' + qualify(m.index, m[1]) + '` = ' + rhs,
            );
        }
    }
    {
        const re = /(?:declare\s+|export\s+)?(enum|interface|class)\s+([A-Za-z_$][\w$]*)/g;
        let m;
        while ((m = re.exec(raw))) {
            const open = raw.indexOf('{', m.index + m[0].length);
            if (open < 0) continue;
            const close = matchBalanced(raw, open, '{', '}');
            if (close < 0) continue;
            blocks.push(
                '- ' + m[1] + ' `' + qualify(m.index, m[2]) + '`: ' + names(topLevels(raw.slice(open + 1, close)).map(memberName)),
            );
        }
    }
    {
        const re = /(?:declare\s+|export\s+)?type\s+([A-Za-z_$][\w$]*)\s*(?:<[^;{}=]*?>)?\s*=/g;
        let m;
        while ((m = re.exec(raw))) {
            const rhs = squeeze(readRhs(raw, m.index + m[0].length));
            types.push('- `' + qualify(m.index, m[1]) + '` = ' + (rhs.startsWith('{') ? objectShape(rhs) : rhs).slice(0, 260));
        }
    }
    const out = [];
    for (const [label, items] of [
        ['Functions', [...new Set(functions)].map((line) => '- ' + line)],
        ['Constants', [...new Set(consts)].map((line) => '- ' + line)],
        ['Enums', blocks.filter((line) => line.startsWith('- enum'))],
        ['Interfaces', blocks.filter((line) => line.startsWith('- interface'))],
        ['Types', [...new Set(types)]],
        ['Classes', blocks.filter((line) => line.startsWith('- class'))],
        ['Namespaces', namespaces.map((n) => '- `' + n.name + '`')],
    ]) {
        if (items.length) out.push('### ' + label + '\n', ...items, '');
    }
    return { rel, out };
};

const files = walk(typesDir).sort();
const parts = files.map(catalog);
const header = [
    '# Status-bar runtime: API catalog',
    '',
    `Names and signatures of the API that Tavern-Helper (酒馆助手) ${version} exposes to scripts,`,
    'extracted from the type declarations it ships (`@types/**/*.d.ts`). It is the compatibility',
    'target of the native runtime: a status bar written for Tavern-Helper should run unchanged.',
    '',
    '- Source of truth for semantics: the declarations themselves, in the live install at',
    '  `~/tauritavern-termux-arm64/data/default-user/extensions/JS-Slash-Runner/@types/`',
    '  (read only; the extension is distributed under the Aladdin Free Public License 9 —',
    '  read it as a specification, never copy its code).',
    '- This file lists names and signatures only; JSDoc, examples and overloads are dropped.',
    '  Regenerate with `node scripts/statusbar-api-catalog.mjs`.',
    '- `@types/function/*` are host functions; `@types/iframe/*` is what a rendered iframe',
    '  additionally sees (events, exported namespaces, script folders).',
    '',
].join('\n');

const body = parts.map(({ rel, out }) => '\n## `@types/' + rel + '`\n' + out.join('\n') + '\n').join('');
fs.mkdirSync(path.dirname(outFile), { recursive: true });
fs.writeFileSync(outFile, header + body);
const count = (re) => (body.match(re) ?? []).length;
console.log(
    `wrote ${path.relative(repoRoot, outFile)}: ${files.length} files, ` +
        `${count(/^- `[A-Za-z_$][\w$.]*(<[^>]*>)?\(/gm)} functions, ${count(/^- enum /gm)} enums, ` +
        `${count(/^- interface /gm)} interfaces, ${count(/^- class /gm)} classes, ` +
        `${count(/^- `[A-Za-z_$][\w$.]*` = /gm)} types, ${count(/^- `[A-Za-z_$][\w$.]*` = /gm)} constants`,
);
