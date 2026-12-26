#!/usr/bin/env node
// Exercises the `/api/v1` facade against a running RustTavern.
//
// There is no browser automation on the build machine, so this script is how
// the facade is verified: it walks the read-only resources, checks the error
// contract and the CSRF rule, and confirms the event feed answers. Run it
// against a test instance (separate directory, copied data, own port):
//
//   node scripts/api-v1-smoke.mjs --base http://127.0.0.1:8010
//   node scripts/api-v1-smoke.mjs --base http://127.0.0.1:8010 --basic admin:secret --json out.json
//   node scripts/api-v1-smoke.mjs --base http://127.0.0.1:8010 --snapshot ~/rt-snapshots   (HTML to open in a browser)
//
// Exit code 0 only when every check passes. The Wave A section creates a
// temporary connection profile, a dummy secret and an assistant topic chat,
// then deletes them and restores the prior connection settings before exiting;
// the other writes are error contracts that fail validation before saving.
// The model-listing check points at a closed local port, so no external LLM
// API key or network access is needed.
import fs from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import path from 'node:path';

const args = parseArgs(process.argv.slice(2));
const BASE = (args.base ?? process.env.RUSTTAVERN_URL ?? 'http://127.0.0.1:8000').replace(/\/$/, '');
const CSRF_HEADER = 'x-tt-invoke';
const AUTH = args.basic ? `Basic ${Buffer.from(args.basic).toString('base64')}` : null;

const results = [];
let failures = 0;

function parseArgs(argv) {
    const out = {};
    for (let i = 0; i < argv.length; i++) {
        const arg = argv[i];
        if (arg === '--json') out.json = argv[++i];
        else if (arg.startsWith('--')) {
            const equals = arg.indexOf('=');
            if (equals > 0) out[arg.slice(2, equals)] = arg.slice(equals + 1);
            else out[arg.slice(2)] = argv[++i];
        }
    }
    return out;
}

async function request(path, { method = 'GET', csrf = true, body = null, signal, headers: extraHeaders = null } = {}) {
    const headers = { accept: 'application/json' };
    if (csrf) headers[CSRF_HEADER] = '1';
    if (AUTH) headers.authorization = AUTH;
    if (body !== null) headers['content-type'] = 'application/json';
    if (extraHeaders) Object.assign(headers, extraHeaders);
    let response;
    try {
        response = await fetch(`${BASE}${path}`, { method, headers, body, signal });
    } catch (error) {
        // Status 0 means the server could not be reached at all.
        return { status: 0, headers: new Headers(), text: '', json: null, error: String(error) };
    }
    const text = await response.text();
    let json = null;
    try {
        json = JSON.parse(text);
    } catch {
        // Not JSON: callers look at the status or the raw text.
    }
    return { status: response.status, headers: response.headers, text, json };
}

function report(name, passed, detail) {
    results.push({ name, passed, detail });
    if (!passed) failures++;
    console.log(`${passed ? 'PASS' : 'FAIL'}  ${name}${detail ? `  — ${detail}` : ''}`);
}

function expectError(response, status, code) {
    if (response.status !== status) return `expected HTTP ${status}, got ${response.status}`;
    const actual = response.json?.error?.code;
    if (actual !== code) return `expected error code ${code}, got ${JSON.stringify(actual)}`;
    if (typeof response.json?.error?.message !== 'string' || !response.json.error.message) {
        return 'error message is missing';
    }
    return null;
}

/** Raw HTTP GET without automatic decompression, for header checks (gzip). */
function rawGet(path, headers = {}) {
    return new Promise((resolve, reject) => {
        const url = new URL(`${BASE}${path}`);
        const client = url.protocol === 'https:' ? https : http;
        const req = client.request(url, { method: 'GET', headers }, (res) => {
            const chunks = [];
            res.on('data', (chunk) => chunks.push(chunk));
            res.on('end', () =>
                resolve({
                    status: res.statusCode ?? 0,
                    headers: res.headers,
                    body: Buffer.concat(chunks),
                }),
            );
        });
        req.on('error', reject);
        req.end();
    });
}

const encode = (value) => encodeURIComponent(value);

async function main() {
    console.log(`base: ${BASE}`);

    const health = await request('/api/v1/health', { csrf: false });
    report('health', health.status === 200 && health.text.trim() === 'ok', health.error ?? `HTTP ${health.status}`);
    if (health.status === 0) {
        console.log('server unreachable: start a test instance first (see the header of this script)');
        process.exit(2);
    }

    const gzipSettings = await rawGet('/api/v1/settings', {
        accept: 'application/json',
        'accept-encoding': 'gzip',
        ...(AUTH ? { authorization: AUTH } : {}),
    });
    const gzipMagic = gzipSettings.body.length >= 2 && gzipSettings.body[0] === 0x1f && gzipSettings.body[1] === 0x8b;
    report(
        'GET /settings with Accept-Encoding: gzip returns gzip-encoded JSON',
        gzipSettings.status === 200 &&
            String(gzipSettings.headers['content-encoding'] ?? '').toLowerCase() === 'gzip' &&
            String(gzipSettings.headers['vary'] ?? '').toLowerCase().includes('accept-encoding') &&
            gzipMagic,
        `HTTP ${gzipSettings.status}, ${gzipSettings.body.length} compressed bytes`,
    );

    const missingCharacter = await request('/api/v1/characters/__no_such_character__');
    report(
        'error contract: unknown character → 404 not_found',
        !expectError(missingCharacter, 404, 'not_found'),
        expectError(missingCharacter, 404, 'not_found') ?? missingCharacter.json.error.message,
    );

    const badPresetType = await request('/api/v1/presets/claude');
    const badPresetProblem = expectError(badPresetType, 400, 'bad_request');
    report('error contract: unknown preset kind → 400 bad_request', !badPresetProblem, badPresetProblem ?? '');

    const unknownRoute = await request('/api/v1/nope', { csrf: false });
    report('unknown /api/v1 path is not 200', unknownRoute.status === 404, `HTTP ${unknownRoute.status}`);

    const noCsrf = await request('/api/v1/characters', { method: 'POST', csrf: false, body: '{}' });
    report('write without the CSRF header is refused', noCsrf.status === 403, `HTTP ${noCsrf.status}`);
    const withCsrf = await request('/api/v1/characters', { method: 'POST', body: '{}' });
    const withCsrfProblem = expectError(withCsrf, 400, 'bad_request');
    report('write with the CSRF header reaches the router', !withCsrfProblem, withCsrfProblem ?? `HTTP ${withCsrf.status}`);

    // Write routes are exercised only through non-destructive error contracts:
    // each check fails before any data is written.
    const badImport = await request('/api/v1/characters/import', {
        method: 'POST',
        body: JSON.stringify({ format: 'yaml' }),
    });
    const badImportProblem = expectError(badImport, 400, 'bad_request');
    report('POST /characters/import rejects an unknown format → 400 bad_request', !badImportProblem, badImportProblem ?? '');

    const updateMissingCharacter = await request(`/api/v1/characters/${encode('__no_such_character__')}`, {
        method: 'PUT',
        body: JSON.stringify({ description: 'probe' }),
    });
    const updateMissingProblem = expectError(updateMissingCharacter, 404, 'not_found');
    report('PUT /characters/{name} for an unknown card → 404 not_found', !updateMissingProblem, updateMissingProblem ?? '');

    const deleteMissingCharacter = await request(`/api/v1/characters/${encode('__no_such_character__')}?delete_chats=false`, {
        method: 'DELETE',
    });
    const deleteMissingCharacterProblem = expectError(deleteMissingCharacter, 404, 'not_found');
    report('DELETE /characters/{name} for an unknown card → 404 not_found', !deleteMissingCharacterProblem, deleteMissingCharacterProblem ?? '');

    const createMissingChat = await request(`/api/v1/chats/${encode('__no_such_character__')}`, {
        method: 'POST',
        body: '{}',
    });
    const createMissingChatProblem = expectError(createMissingChat, 404, 'not_found');
    report('POST /chats/{character} for an unknown character → 404 not_found', !createMissingChatProblem, createMissingChatProblem ?? '');

    const badSaveChat = await request(`/api/v1/chats/${encode('__no_such_character__')}/${encode('__no_such_chat__.jsonl')}`, {
        method: 'PUT',
        body: JSON.stringify({ messages: 'not-an-array' }),
    });
    const badSaveChatProblem = expectError(badSaveChat, 400, 'bad_request');
    report('PUT /chats/{character}/{file} with an invalid body → 400 bad_request', !badSaveChatProblem, badSaveChatProblem ?? '');

    const deleteMissingChat = await request(`/api/v1/chats/${encode('__no_such_character__')}/${encode('__no_such_chat__.jsonl')}`, {
        method: 'DELETE',
    });
    const deleteMissingChatProblem = expectError(deleteMissingChat, 404, 'not_found');
    report('DELETE /chats/{character}/{file} for an unknown chat → 404 not_found', !deleteMissingChatProblem, deleteMissingChatProblem ?? '');

    const checkpointMissingChat = await request('/api/v1/chats/checkpoint', {
        method: 'POST',
        body: JSON.stringify({
            character: '__no_such_character__',
            chat_file: '__no_such_chat__.jsonl',
            keep_until_index: 0,
        }),
    });
    const checkpointMissingChatProblem = expectError(checkpointMissingChat, 404, 'not_found');
    report(
        'POST /chats/checkpoint for an unknown chat → 404 not_found',
        !checkpointMissingChatProblem,
        checkpointMissingChatProblem ?? '',
    );

    const badSettingsPatch = await request('/api/v1/settings', {
        method: 'PATCH',
        body: JSON.stringify({ patch: [] }),
    });
    const badSettingsPatchProblem = expectError(badSettingsPatch, 400, 'bad_request');
    report('PATCH /settings with a non-object patch → 400 bad_request', !badSettingsPatchProblem, badSettingsPatchProblem ?? '');

    const badVariablesWrite = await request('/api/v1/variables', {
        method: 'PUT',
        body: JSON.stringify({ local: { probe: 1 } }),
    });
    const badVariablesWriteProblem = expectError(badVariablesWrite, 400, 'bad_request');
    report('PUT /variables without chat locators → 400 bad_request', !badVariablesWriteProblem, badVariablesWriteProblem ?? '');

    const badWorldInfoWrite = await request(`/api/v1/worldinfo/${encode('__no_such_world__')}`, {
        method: 'PUT',
        body: JSON.stringify({}),
    });
    const badWorldInfoWriteProblem = expectError(badWorldInfoWrite, 400, 'bad_request');
    report('PUT /worldinfo/{name} without entries → 400 bad_request', !badWorldInfoWriteProblem, badWorldInfoWriteProblem ?? '');

    const deleteMissingWorldInfo = await request(`/api/v1/worldinfo/${encode('__no_such_world__')}`, {
        method: 'DELETE',
    });
    const deleteMissingWorldInfoProblem = expectError(deleteMissingWorldInfo, 404, 'not_found');
    report('DELETE /worldinfo/{name} for an unknown book → 404 not_found', !deleteMissingWorldInfoProblem, deleteMissingWorldInfoProblem ?? '');

    const badPresetWrite = await request(`/api/v1/presets/${encode('claude')}/${encode('__no_such_preset__')}`, {
        method: 'PUT',
        body: JSON.stringify({ temperature: 0.7 }),
    });
    const badPresetWriteProblem = expectError(badPresetWrite, 400, 'bad_request');
    report('PUT /presets/{type}/{name} with an unknown kind → 400 bad_request', !badPresetWriteProblem, badPresetWriteProblem ?? '');

    const deleteMissingPreset = await request(`/api/v1/presets/${encode('chat_completion')}/${encode('__no_such_preset__')}`, {
        method: 'DELETE',
    });
    const deleteMissingPresetProblem = expectError(deleteMissingPreset, 404, 'not_found');
    report('DELETE /presets/{type}/{name} for an unknown preset → 404 not_found', !deleteMissingPresetProblem, deleteMissingPresetProblem ?? '');

    const characters = await request('/api/v1/characters');
    const characterList = Array.isArray(characters.json) ? characters.json : [];
    report(
        'GET /characters lists cards',
        characters.status === 200 && characterList.every((card) => typeof card.name === 'string' && card.shallow === true),
        `${characterList.length} cards`,
    );

    let firstChat = null;
    let greeting = null;
    if (characterList.length > 0) {
        const name = characterList[0].name;
        const card = await request(`/api/v1/characters/${encode(name)}`);
        report(
            `GET /characters/{name} returns a whole card`,
            card.status === 200 && card.json?.name === name && typeof card.json?.first_mes === 'string',
            `${card.json?.description?.length ?? 0} chars of description`,
        );

        const chats = await request(`/api/v1/characters/${encode(name)}/chats`);
        const chatList = Array.isArray(chats.json) ? chats.json : [];
        report(
            'GET /characters/{name}/chats lists chats',
            chats.status === 200 && chatList.every((chat) => typeof chat.file_name === 'string'),
            `${chatList.length} chats`,
        );
        firstChat = chatList[0] ?? null;
    }

    const chats = await request('/api/v1/chats');
    const chatList = Array.isArray(chats.json) ? chats.json : [];
    report('GET /chats lists every chat', chats.status === 200, `${chatList.length} chats`);
    firstChat ??= chatList[0] ?? null;

    if (firstChat) {
        const path = `/api/v1/chats/${encode(firstChat.character_name)}/${encode(firstChat.file_name)}`;
        const chat = await request(path);
        report(
            'GET /chats/{character}/{file} returns messages',
            chat.status === 200 && Array.isArray(chat.json?.messages) && chat.json.messages.every((m) => typeof m.mes === 'string'),
            `${chat.json?.messages?.length ?? 0} messages`,
        );
        const chatEtag = chat.headers.get('etag');
        report(
            'GET /chats/{character}/{file} returns chat_hash, ETag and message_id',
            chat.status === 200 &&
                typeof chat.json?.chat_hash === 'string' &&
                chat.json.chat_hash.length > 0 &&
                chatEtag === `"${chat.json.chat_hash}"` &&
                Array.isArray(chat.json?.messages) &&
                chat.json.messages.every((message) => typeof message.message_id === 'string' && message.message_id.length > 0),
            `hash ${String(chat.json?.chat_hash ?? '?').slice(0, 12)}, ETag ${String(chatEtag ?? 'missing')}`,
        );
        const fullTotal = chat.json?.total_messages;
        if (typeof fullTotal === 'number' && fullTotal > 0) {
            const tailed = await request(`${path}?tail=1`);
            const tailedMessages = Array.isArray(tailed.json?.messages) ? tailed.json.messages : [];
            report(
                'GET /chats/{character}/{file}?tail=1 returns the last window with the full-chat hash',
                tailed.status === 200 &&
                    tailedMessages.length === 1 &&
                    tailed.json?.total_messages === fullTotal &&
                    tailed.json?.offset === fullTotal - 1 &&
                    tailed.json?.has_more === (fullTotal > 1) &&
                    tailed.json?.chat_hash === chat.json?.chat_hash,
                `${tailedMessages.length} of ${String(tailed.json?.total_messages ?? '?')} messages, offset ${String(tailed.json?.offset ?? '?')}`,
            );
        } else {
            report(
                'GET /chats/{character}/{file}?tail=1 returns the last window with the full-chat hash',
                false,
                'chat has no messages',
            );
        }
        if (chat.status === 200 && typeof chat.json?.chat_hash === 'string') {
            const staleSave = await request(path, {
                method: 'PUT',
                body: JSON.stringify({
                    base_hash: '00000000000000000000000000000000',
                    messages: [{ name: 'Smoke', is_user: true, mes: 'stale base hash probe' }],
                }),
            });
            const staleDetails = staleSave.json?.error?.details;
            report(
                'PUT /chats/{character}/{file} with a stale base_hash → 409 conflict',
                staleSave.status === 409 &&
                    staleSave.json?.error?.code === 'conflict' &&
                    staleDetails?.current_hash === chat.json.chat_hash &&
                    Array.isArray(staleDetails?.latest_messages) &&
                    staleDetails.latest_messages.every((message) => typeof message.message_id === 'string') &&
                    staleDetails?.latest_metadata !== undefined,
                staleSave.status === 409
                    ? `current_hash ${String(staleDetails?.current_hash ?? '?').slice(0, 12)}`
                    : `HTTP ${staleSave.status}`,
            );
            const staleIfMatch = await request(path, {
                method: 'PUT',
                headers: { 'if-match': '"stale-hash"' },
                body: JSON.stringify({ messages: [{ name: 'Smoke', is_user: true, mes: 'stale if-match probe' }] }),
            });
            report(
                'PUT /chats/{character}/{file} with a stale If-Match → 409 conflict',
                staleIfMatch.status === 409 && staleIfMatch.json?.error?.code === 'conflict',
                staleIfMatch.status === 409 ? 'conflict' : `HTTP ${staleIfMatch.status}`,
            );
        }
        greeting = chat.json?.messages?.find((message) => !message.is_system && !message.is_user)?.mes ?? chat.json?.messages?.[0]?.mes ?? null;
    }

    const worldInfo = await request('/api/v1/worldinfo');
    const books = Array.isArray(worldInfo.json) ? worldInfo.json : [];
    report('GET /worldinfo lists books', worldInfo.status === 200 && books.every((b) => typeof b.name === 'string'), `${books.length} books`);
    if (books.length > 0) {
        const book = await request(`/api/v1/worldinfo/${encode(books[0].name)}`);
        const entries = Object.keys(book.json?.entries ?? {}).length;
        report('GET /worldinfo/{name} returns a book', book.status === 200 && book.json?.entries !== undefined, `${entries} entries`);
    }

    for (const kind of ['chat_completion', 'instruct', 'context']) {
        const presets = await request(`/api/v1/presets/${kind}`);
        const names = Array.isArray(presets.json) ? presets.json : [];
        report(`GET /presets/${kind} lists names`, presets.status === 200 && names.every((n) => typeof n === 'string'), `${names.length} presets`);
        if (names.length > 0) {
            const preset = await request(`/api/v1/presets/${kind}/${encode(names[0])}`);
            report(
                `GET /presets/${kind}/{name} returns a preset`,
                preset.status === 200 && preset.json?.name === names[0] && preset.json?.data !== undefined,
                Object.keys(preset.json?.data ?? {}).length + ' top-level keys',
            );
        }
    }

    const personas = await request('/api/v1/personas');
    const personaList = Array.isArray(personas.json) ? personas.json : [];
    report(
        'GET /personas lists the user identities',
        personas.status === 200 && personaList.every((p) => typeof p.avatar === 'string' && typeof p.name === 'string'),
        `${personaList.length} personas`,
    );

    const groups = await request('/api/v1/groups');
    const groupList = Array.isArray(groups.json) ? groups.json : [];
    report('GET /groups lists group chats', groups.status === 200 && groupList.every((g) => typeof g.id === 'string'), `${groupList.length} groups`);
    if (groupList.length > 0) {
        const group = await request(`/api/v1/groups/${encode(groupList[0].id)}`);
        report('GET /groups/{id} returns a group', group.status === 200 && group.json?.id === groupList[0].id);
    }

    const settings = await request('/api/v1/settings');
    const silly = settings.json?.sillytavern;
    report(
        'GET /settings returns both documents and a revision',
        settings.status === 200 &&
            typeof settings.json?.rusttavern === 'object' &&
            typeof silly === 'object' &&
            typeof settings.json?.revision?.settings_hash === 'string',
        `settings hash ${String(settings.json?.revision?.settings_hash ?? '').slice(0, 12)}, ${Object.keys(silly ?? {}).length} top-level keys`,
    );

    const regex = await request('/api/v1/regex/apply', {
        method: 'POST',
        body: JSON.stringify({ text: 'Nothing to replace here.', placement: 'ai_output', depth: 0 }),
    });
    report(
        'POST /regex/apply answers with the text and a per-script report',
        regex.status === 200 && typeof regex.json?.text === 'string' && Array.isArray(regex.json?.runs) && regex.json?.sources !== undefined,
        `${regex.json?.runs?.length ?? '?'} scripts considered`,
    );
    const badRegex = await request('/api/v1/regex/apply', { method: 'POST', body: JSON.stringify({ text: 'x', placement: 'nowhere' }) });
    const badRegexProblem = expectError(badRegex, 400, 'bad_request');
    report('POST /regex/apply with an unknown placement → 400 bad_request', !badRegexProblem, badRegexProblem ?? '');

    const render = await request('/api/v1/render', {
        method: 'POST',
        body: JSON.stringify({ text: 'Hello **world** — "quoted"\n\n```html\n<html><body>card</body></html>\n```', placement: 'ai_output', depth: 0 }),
    });
    report(
        'POST /render answers with safe HTML',
        render.status === 200 &&
            render.json?.html?.includes('<strong>world</strong>') &&
            render.json?.html?.includes('data-render="html"') &&
            Array.isArray(render.json?.runs) &&
            render.json?.rules_applied === true,
        `${render.json?.html?.length ?? 0} chars of HTML`,
    );
    if (args.snapshot && render.json?.html) {
        const greetingRender = greeting
            ? await request('/api/v1/render', { method: 'POST', body: JSON.stringify({ text: greeting, placement: 'ai_output', is_first: true }) })
            : null;
        fs.mkdirSync(args.snapshot, { recursive: true });
        const target = path.join(args.snapshot, 'render-snapshot.html');
        fs.writeFileSync(
            target,
            '<!doctype html><meta charset="utf-8"><title>render snapshot</title><body style="background:#141414;color:#eee;font:16px/1.6 sans-serif;max-width:720px;margin:24px auto">' +
                `<h3>sample</h3><div class="mes_text">${render.json.html}</div>` +
                (greetingRender?.json?.html ? `<h3>greeting</h3><div class="mes_text">${greetingRender.json.html}</div>` : ''),
        );
        console.log(`snapshot written to ${target}`);
    }

    const scope = firstChat ? { character: firstChat.character_name, chat: firstChat.file_name } : characterList.length > 0 ? { character: characterList[0].name } : {};
    const expanded = await request('/api/v1/macros/expand', {
        method: 'POST',
        body: JSON.stringify({ text: '{{char}} / {{user}} / {{setvar::probe::1}}{{getvar::probe}}', ...scope }),
    });
    report(
        'POST /macros/expand expands names and variables',
        expanded.status === 200 && typeof expanded.json?.text === 'string' && !expanded.json.text.includes('{{') && expanded.json?.variables?.global !== undefined,
        JSON.stringify(expanded.json?.text ?? expanded.text).slice(0, 60),
    );

    const variables = await request('/api/v1/variables');
    report(
        'GET /variables returns the stored variables',
        variables.status === 200 && variables.json?.global !== undefined && variables.json?.local !== undefined,
        `${Object.keys(variables.json?.global ?? {}).length} global`,
    );

    const activation = await request('/api/v1/worldinfo/activate', {
        method: 'POST',
        body: JSON.stringify({ messages: ['A sword and a shield.'], dry_run: true, ...scope }),
    });
    report(
        'POST /worldinfo/activate answers with buckets and a report',
        activation.status === 200 &&
            Array.isArray(activation.json?.before) &&
            Array.isArray(activation.json?.after) &&
            Array.isArray(activation.json?.activated) &&
            activation.json?.settings?.depth !== undefined &&
            typeof activation.json?.entries_in_scope === 'number',
        `${activation.json?.entries_in_scope ?? '?'} entries in scope, ${activation.json?.activated?.length ?? '?'} activated`,
    );

    const assembled = await request('/api/v1/prompt/assemble', {
        method: 'POST',
        body: JSON.stringify({ messages: [{ role: 'user', content: 'Hello there.' }], max_context: 8000, ...scope }),
    });
    report(
        'POST /prompt/assemble answers with the message list and its sources',
        assembled.status === 200 &&
            Array.isArray(assembled.json?.messages) &&
            typeof assembled.json?.total_tokens === 'number' &&
            typeof assembled.json?.history_sent === 'number' &&
            ['tokenizer', 'estimate'].includes(assembled.json?.counting),
        `${assembled.json?.messages?.length ?? '?'} messages, ${assembled.json?.total_tokens ?? '?'} tokens, counting by ${assembled.json?.counting ?? '?'}`,
    );
    const breakdown = assembled.json?.breakdown;
    const breakdownParts = breakdown
        ? ['system', 'character', 'world_info', 'history', 'other'].reduce((sum, key) => sum + (breakdown[key] ?? 0), 0)
        : -1;
    report(
        'POST /prompt/assemble includes a token breakdown and max_context',
        assembled.status === 200 &&
            breakdown !== null &&
            typeof breakdown === 'object' &&
            breakdownParts === breakdown?.total &&
            breakdown?.total === assembled.json?.total_tokens &&
            typeof breakdown?.max_context === 'number' &&
            breakdown.max_context >= 8000,
        breakdown ? `${breakdownParts} of ${breakdown.total} across buckets, max_context ${breakdown.max_context}` : 'missing breakdown',
    );
    const inspectorArrays = ['preset_entries', 'world_info_entries', 'macro_effects', 'regex_effects'];
    const arrayFieldsPresent = inspectorArrays.every((key) => Array.isArray(assembled.json?.[key]));
    const presetEntries = Array.isArray(assembled.json?.preset_entries) ? assembled.json.preset_entries : [];
    const presetEntriesShaped = presetEntries.every(
        (entry) =>
            typeof entry?.identifier === 'string' &&
            typeof entry?.name === 'string' &&
            typeof entry?.activated === 'boolean' &&
            typeof entry?.token_count === 'number' &&
            typeof entry?.content_preview === 'string',
    );
    const wirePreview = assembled.json?.wire_payload_preview;
    report(
        'POST /prompt/assemble returns the inspector fields and wire payload preview',
        assembled.status === 200 &&
            arrayFieldsPresent &&
            presetEntriesShaped &&
            wirePreview !== null &&
            typeof wirePreview === 'object',
        `${presetEntries.length} preset entries, ${assembled.json?.world_info_entries?.length ?? '?'} world entries, wire ${wirePreview ? 'object' : 'missing'}`,
    );

    const abortUnknown = await request('/api/v1/generation/abort', {
        method: 'POST',
        body: JSON.stringify({ generation_id: '__no_such_generation__' }),
    });
    report(
        'POST /generation/abort for an unknown id answers { aborted: false }',
        abortUnknown.status === 200 && abortUnknown.json?.aborted === false,
        JSON.stringify(abortUnknown.json ?? abortUnknown.text.slice(0, 80)),
    );

    const missingGeneration = await request(`/api/v1/generation/${encode('__no_such_generation__')}`);
    const missingGenerationProblem = expectError(missingGeneration, 404, 'not_found');
    report('GET /generation/{id} for an unknown id → 404 not_found', !missingGenerationProblem, missingGenerationProblem ?? '');

    const badGenerationOperation = await request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({ character: 'Alice', operation: 'not-an-operation' }),
    });
    const badGenerationOperationProblem = expectError(badGenerationOperation, 400, 'bad_request');
    report(
        'POST /generation/start with an unknown operation → 400 bad_request',
        !badGenerationOperationProblem,
        badGenerationOperationProblem ?? '',
    );

    const missingCharacterGeneration = await request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({ operation: 'normal' }),
    });
    const missingCharacterGenerationProblem = expectError(missingCharacterGeneration, 400, 'bad_request');
    report(
        'POST /generation/start without character → 400 bad_request',
        !missingCharacterGenerationProblem,
        missingCharacterGenerationProblem ?? '',
    );

    const missingChatGeneration = await request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({ character: 'Alice', operation: 'normal' }),
    });
    const missingChatGenerationProblem = expectError(missingChatGeneration, 400, 'bad_request');
    report(
        'POST /generation/start for a persisting operation without chat → 400 bad_request',
        !missingChatGenerationProblem,
        missingChatGenerationProblem ?? '',
    );

    const badImageAttachment = await request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({
            character: '__no_such_character__',
            chat: '__no_such_chat__.jsonl',
            operation: 'normal',
            attachments: [{ id: 'img-1', kind: 'image', name: 'screen.png', mime_type: 'image/png' }],
        }),
    });
    const badImageAttachmentProblem = expectError(badImageAttachment, 400, 'bad_request');
    report(
        'POST /generation/start rejects an image attachment without data_url → 400 bad_request',
        !badImageAttachmentProblem,
        badImageAttachmentProblem ?? '',
    );

    const attachmentWrongOperation = await request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({
            character: '__no_such_character__',
            chat: '__no_such_chat__.jsonl',
            operation: 'continue',
            attachments: [{ id: 'txt-1', kind: 'text', name: 'notes.md', mime_type: 'text/markdown', text_content: 'smoke notes' }],
        }),
    });
    const attachmentWrongOperationProblem = expectError(attachmentWrongOperation, 400, 'bad_request');
    report(
        'POST /generation/start rejects attachments outside normal generation → 400 bad_request',
        !attachmentWrongOperationProblem,
        attachmentWrongOperationProblem ?? '',
    );

    const branchMissingChat = await request('/api/v1/generation/branch', {
        method: 'POST',
        body: JSON.stringify({ character: '__no_such_character__', chat: '__no_such_chat__.jsonl' }),
    });
    const branchMissingChatProblem = expectError(branchMissingChat, 404, 'not_found');
    report(
        'POST /generation/branch for an unknown chat → 404 not_found',
        !branchMissingChatProblem,
        branchMissingChatProblem ?? '',
    );

    const slashCommands = await request('/api/v1/slash/commands');
    const commandNames = Array.isArray(slashCommands.json?.commands)
        ? slashCommands.json.commands.map((command) => command.name)
        : [];
    report(
        'GET /slash/commands lists the first command batch',
        slashCommands.status === 200 && commandNames.includes('hide') && commandNames.includes('setvar'),
        `${commandNames.length} commands`,
    );

    const slashPreview = await request('/api/v1/slash/execute', {
        method: 'POST',
        body: JSON.stringify({
            command: '/echo hello | /if left=1 rule=eq right=1 {: /echo ok :}',
            dry_run: true,
        }),
    });
    report(
        'POST /slash/execute dry_run previews a valid script',
        slashPreview.status === 200 && slashPreview.json?.preview?.is_valid === true,
        `${slashPreview.json?.preview?.commands?.length ?? '?'} commands parsed`,
    );

    const connectionsBefore = await request('/api/v1/connections');
    report(
        'GET /connections returns the overview',
        connectionsBefore.status === 200 &&
            Array.isArray(connectionsBefore.json?.profiles) &&
            Array.isArray(connectionsBefore.json?.secrets) &&
            typeof connectionsBefore.json?.active === 'object' &&
            connectionsBefore.json.active !== null,
        `${connectionsBefore.json?.profiles?.length ?? '?'} profiles, ${connectionsBefore.json?.secrets?.length ?? '?'} secrets`,
    );
    const previousActiveProfileId = connectionsBefore.json?.active_profile_id ?? null;
    const previousSettings = silly ?? null;

    const smokeSecretValue = 'sk-smoke-dummy';
    const smoke = {
        profileId: null,
        secretId: null,
        assistantName: '助手',
        assistantChat: null,
        assistantCharacterCreated: false,
        extensionId: null,
        groupId: null,
        quickReplyName: null,
        cardName: null,
        cardChat: null,
        compareProfileIds: [],
        compareGenerations: [],
        backupIds: [],
    };

    try {
        const secretsBefore = await request('/api/v1/secrets?key=api_key_custom');
        report(
            'GET /secrets lists masked API keys',
            secretsBefore.status === 200 &&
                secretsBefore.json?.key === 'api_key_custom' &&
                Array.isArray(secretsBefore.json?.items),
            `${secretsBefore.json?.items?.length ?? '?'} items`,
        );

        const createdSecret = await request('/api/v1/secrets', {
            method: 'POST',
            body: JSON.stringify({ key: 'api_key_custom', value: smokeSecretValue, label: 'Smoke Test' }),
        });
        if (typeof createdSecret.json?.id === 'string') smoke.secretId = createdSecret.json.id;
        const createdSecretEchoesRaw = createdSecret.text.includes(smokeSecretValue);
        const createdSecretRegion = createdSecret.json?.masked_value;
        report(
            'POST /secrets masks the key and never echoes the raw value',
            createdSecret.status === 200 &&
                typeof createdSecret.json?.id === 'string' &&
                createdSecret.json?.key === 'api_key_custom' &&
                createdSecret.json?.label === 'Smoke Test' &&
                typeof createdSecretRegion === 'string' &&
                createdSecretRegion.length > 0 &&
                createdSecretRegion !== smokeSecretValue &&
                !createdSecretEchoesRaw,
            createdSecret.status === 200
                ? `masked as ${String(createdSecretRegion)}`
                : `HTTP ${createdSecret.status} ${createdSecret.text.slice(0, 120)}`,
        );

        const listedSecrets = await request('/api/v1/secrets');
        const listedSecretItem = Array.isArray(listedSecrets.json?.items)
            ? listedSecrets.json.items.find((item) => item.id === smoke.secretId)
            : null;
        report(
            'GET /secrets lists the created key masked',
            listedSecrets.status === 200 &&
                listedSecrets.json?.key === 'api_key_custom' &&
                listedSecretItem !== null &&
                listedSecretItem !== undefined &&
                listedSecretItem.masked_value === createdSecretRegion &&
                listedSecretItem.masked_value !== smokeSecretValue &&
                !listedSecrets.text.includes(smokeSecretValue),
            `${listedSecrets.json?.items?.length ?? '?'} items`,
        );

        const smokeUrl = 'http://127.0.0.1:9/v1';
        const createdProfile = await request('/api/v1/connections/profiles', {
            method: 'POST',
            body: JSON.stringify({
                name: 'Smoke Connection',
                format: 'openai_compat',
                url: smokeUrl,
                model: 'smoke-model',
                secret_id: smoke.secretId,
                reasoning_effort: 'low',
                show_thoughts: false,
            }),
        });
        const createdProfileBody = createdProfile.json?.profile;
        if (typeof createdProfileBody?.id === 'string') smoke.profileId = createdProfileBody.id;
        report(
            'POST /connections/profiles creates a smoke profile',
            createdProfile.status === 200 &&
                typeof createdProfileBody?.id === 'string' &&
                createdProfileBody.name === 'Smoke Connection' &&
                createdProfileBody.format === 'openai_compat' &&
                createdProfileBody.url === smokeUrl &&
                createdProfileBody.model === 'smoke-model' &&
                createdProfileBody.secret_id === smoke.secretId &&
                createdProfileBody.reasoning_effort === 'low' &&
                createdProfileBody.show_thoughts === false &&
                Array.isArray(createdProfile.json?.overview?.profiles) &&
                createdProfile.json.overview.profiles.some((profile) => profile.id === createdProfileBody.id) &&
                !createdProfile.text.includes(smokeSecretValue),
            `id ${String(createdProfileBody?.id ?? '?')}`,
        );

        if (smoke.profileId) {
            const updatedProfile = await request(`/api/v1/connections/profiles/${encode(smoke.profileId)}`, {
                method: 'PUT',
                body: JSON.stringify({
                    name: 'Smoke Connection Updated',
                    format: 'openai_compat',
                    url: smokeUrl,
                    model: 'smoke-model-updated',
                    reasoning_effort: 'medium',
                    show_thoughts: true,
                }),
            });
            const updatedProfileBody = updatedProfile.json?.profile;
            report(
                'PUT /connections/profiles/{id} updates the smoke profile',
                updatedProfile.status === 200 &&
                    updatedProfileBody?.id === smoke.profileId &&
                    updatedProfileBody?.name === 'Smoke Connection Updated' &&
                    updatedProfileBody?.model === 'smoke-model-updated' &&
                    updatedProfileBody?.reasoning_effort === 'medium' &&
                    updatedProfileBody?.show_thoughts === true &&
                    updatedProfileBody?.secret_id === smoke.secretId,
                `model ${String(updatedProfileBody?.model ?? '?')}`,
            );

            const activatedProfile = await request(`/api/v1/connections/profiles/${encode(smoke.profileId)}/activate`, {
                method: 'POST',
            });
            report(
                'POST /connections/profiles/{id}/activate switches the active connection',
                activatedProfile.status === 200 &&
                    activatedProfile.json?.active_profile_id === smoke.profileId &&
                    activatedProfile.json?.active?.format === 'openai_compat' &&
                    activatedProfile.json?.active?.url === smokeUrl &&
                    activatedProfile.json?.active?.model === 'smoke-model-updated' &&
                    activatedProfile.json?.active?.secret_id === smoke.secretId,
                `active ${String(activatedProfile.json?.active_profile_id ?? '?')}`,
            );

            const quickSwitch = await request('/api/v1/connections/quick-switch', {
                method: 'POST',
                body: JSON.stringify({
                    profile_id: smoke.profileId,
                    model: 'smoke-model-quick',
                    preset: 'SmokePreset',
                    reasoning_effort: 'high',
                    show_thoughts: true,
                }),
            });
            const quickSwitchProfile = Array.isArray(quickSwitch.json?.profiles)
                ? quickSwitch.json.profiles.find((profile) => profile.id === smoke.profileId)
                : null;
            report(
                'POST /connections/quick-switch updates the active connection',
                quickSwitch.status === 200 &&
                    quickSwitch.json?.active_profile_id === smoke.profileId &&
                    quickSwitch.json?.active?.model === 'smoke-model-quick' &&
                    quickSwitch.json?.active?.preset === 'SmokePreset' &&
                    quickSwitch.json?.active?.reasoning_effort === 'high' &&
                    quickSwitch.json?.active?.show_thoughts === true &&
                    quickSwitchProfile?.model === 'smoke-model-quick' &&
                    quickSwitchProfile?.reasoning_effort === 'high' &&
                    quickSwitchProfile?.show_thoughts === true,
                `active model ${String(quickSwitch.json?.active?.model ?? '?')}`,
            );

            const models = await request('/api/v1/connections/models', {
                method: 'POST',
                body: JSON.stringify({ profile_id: smoke.profileId, format: 'openai_compat', url: smokeUrl }),
            });
            report(
                'POST /connections/models reports an unreachable endpoint gracefully at HTTP 200',
                models.status === 200 &&
                    models.json?.ok === false &&
                    Array.isArray(models.json?.models) &&
                    models.json.models.length === 0 &&
                    typeof models.json?.error === 'string' &&
                    models.json.error.length > 0 &&
                    typeof models.json?.latency_ms === 'number',
                models.status === 200
                    ? `ok=false, ${String(models.json?.error).slice(0, 60)}`
                    : `HTTP ${models.status} ${models.text.slice(0, 120)}`,
            );

            const deletedProfile = await request(`/api/v1/connections/profiles/${encode(smoke.profileId)}`, {
                method: 'DELETE',
            });
            const deletedProfileId = smoke.profileId;
            if (deletedProfile.status === 200) smoke.profileId = null;
            report(
                'DELETE /connections/profiles/{id} removes the smoke profile',
                deletedProfile.status === 200 &&
                    Array.isArray(deletedProfile.json?.profiles) &&
                    !deletedProfile.json.profiles.some((profile) => profile.id === deletedProfileId) &&
                    deletedProfile.json?.active_profile_id !== deletedProfileId,
                deletedProfile.status === 200
                    ? `${deletedProfile.json?.profiles?.length ?? '?'} profiles left`
                    : `HTTP ${deletedProfile.status} ${deletedProfile.text.slice(0, 120)}`,
            );
        } else {
            report('PUT /connections/profiles/{id} updates the smoke profile', false, 'profile was not created');
            report('POST /connections/profiles/{id}/activate switches the active connection', false, 'profile was not created');
            report('POST /connections/quick-switch updates the active connection', false, 'profile was not created');
            report('POST /connections/models reports an unreachable endpoint gracefully at HTTP 200', false, 'profile was not created');
            report('DELETE /connections/profiles/{id} removes the smoke profile', false, 'profile was not created');
        }

        if (smoke.secretId) {
            const deletedSecretId = smoke.secretId;
            const deletedSecret = await request(`/api/v1/secrets/${encode('api_key_custom')}/${encode(deletedSecretId)}`, {
                method: 'DELETE',
            });
            if (deletedSecret.status === 200 && deletedSecret.json?.deleted === true) smoke.secretId = null;
            report(
                'DELETE /secrets/{key}/{id} removes the smoke secret',
                deletedSecret.status === 200 && deletedSecret.json?.deleted === true,
                deletedSecret.status === 200
                    ? `deleted=${String(deletedSecret.json?.deleted)}`
                    : `HTTP ${deletedSecret.status} ${deletedSecret.text.slice(0, 120)}`,
            );
            const secretsAfterDelete = await request('/api/v1/secrets?key=api_key_custom');
            report(
                'GET /secrets no longer lists the deleted smoke secret',
                secretsAfterDelete.status === 200 &&
                    Array.isArray(secretsAfterDelete.json?.items) &&
                    !secretsAfterDelete.json.items.some((item) => item.id === deletedSecretId) &&
                    !secretsAfterDelete.text.includes(smokeSecretValue),
                `${secretsAfterDelete.json?.items?.length ?? '?'} items left`,
            );
        } else {
            report('DELETE /secrets/{key}/{id} removes the smoke secret', false, 'secret was not created');
        }

        const extensionsBefore = await request('/api/v1/extensions');
        report(
            'GET /extensions lists Pi extensions',
            extensionsBefore.status === 200 &&
                Array.isArray(extensionsBefore.json?.extensions) &&
                extensionsBefore.json.extensions.some((extension) => typeof extension.id === 'string' && typeof extension.builtin === 'boolean'),
            `${extensionsBefore.json?.extensions?.length ?? '?'} extensions`,
        );

        const createdExtension = await request('/api/v1/extensions', {
            method: 'POST',
            body: JSON.stringify({
                name: 'Smoke Extension',
                description: 'temporary smoke test extension',
                code: 'export default function (pi) {}\n',
            }),
        });
        if (typeof createdExtension.json?.id === 'string') smoke.extensionId = createdExtension.json.id;
        report(
            'POST /extensions creates a temporary extension',
            createdExtension.status === 201 &&
                typeof createdExtension.json?.id === 'string' &&
                createdExtension.json?.name === 'Smoke Extension' &&
                createdExtension.json?.builtin === false &&
                createdExtension.json?.enabled === true &&
                typeof createdExtension.json?.code === 'string',
            `id ${String(createdExtension.json?.id ?? '?')}`,
        );

        if (smoke.extensionId) {
            const fetchedExtension = await request(`/api/v1/extensions/${encode(smoke.extensionId)}`);
            report(
                'GET /extensions/{id} returns the extension with its code',
                fetchedExtension.status === 200 &&
                    fetchedExtension.json?.id === smoke.extensionId &&
                    fetchedExtension.json?.code === 'export default function (pi) {}\n',
                fetchedExtension.status === 200 ? `id ${smoke.extensionId}` : `HTTP ${fetchedExtension.status}`,
            );

            const toggledExtension = await request(`/api/v1/extensions/${encode(smoke.extensionId)}/toggle`, {
                method: 'PATCH',
                body: JSON.stringify({ enabled: false }),
            });
            report(
                'PATCH /extensions/{id}/toggle disables the extension',
                toggledExtension.status === 200 &&
                    toggledExtension.json?.id === smoke.extensionId &&
                    toggledExtension.json?.enabled === false,
                toggledExtension.status === 200
                    ? `enabled=${String(toggledExtension.json?.enabled)}`
                    : `HTTP ${toggledExtension.status} ${toggledExtension.text.slice(0, 120)}`,
            );

            const updatedExtension = await request(`/api/v1/extensions/${encode(smoke.extensionId)}`, {
                method: 'PUT',
                body: JSON.stringify({
                    name: 'Smoke Extension Updated',
                    description: 'temporary smoke test extension',
                    code: 'export default function (pi) {}\n',
                }),
            });
            report(
                'PUT /extensions/{id} updates the extension',
                updatedExtension.status === 200 &&
                    updatedExtension.json?.id === smoke.extensionId &&
                    updatedExtension.json?.name === 'Smoke Extension Updated' &&
                    updatedExtension.json?.enabled === false,
                `name ${String(updatedExtension.json?.name ?? '?')}`,
            );

            const deletedExtension = await request(`/api/v1/extensions/${encode(smoke.extensionId)}`, {
                method: 'DELETE',
            });
            if (deletedExtension.status === 200 && deletedExtension.json?.deleted === true) smoke.extensionId = null;
            report(
                'DELETE /extensions/{id} removes the temporary extension',
                deletedExtension.status === 200 && deletedExtension.json?.deleted === true,
                `deleted=${String(deletedExtension.json?.deleted)}`,
            );
        } else {
            report('GET /extensions/{id} returns the extension with its code', false, 'extension was not created');
            report('PATCH /extensions/{id}/toggle disables the extension', false, 'extension was not created');
            report('PUT /extensions/{id} updates the extension', false, 'extension was not created');
            report('DELETE /extensions/{id} removes the temporary extension', false, 'extension was not created');
        }

        const diceRoll = await request('/api/v1/dice/roll', {
            method: 'POST',
            body: JSON.stringify({ formula: '2d20kh1+5', label: 'Smoke Check', dc: 15 }),
        });
        report(
            'POST /dice/roll rolls 2d20kh1+5 against DC 15',
            diceRoll.status === 200 &&
                diceRoll.json?.result?.formula === '2d20kh1+5' &&
                typeof diceRoll.json?.result?.total === 'number' &&
                typeof diceRoll.json?.result?.summary === 'string' &&
                Array.isArray(diceRoll.json?.result?.terms) &&
                diceRoll.json?.result?.dc === 15,
            diceRoll.status === 200
                ? `total ${String(diceRoll.json?.result?.total)}`
                : `HTTP ${diceRoll.status} ${diceRoll.text.slice(0, 120)}`,
        );

        const toolsList = await request('/api/v1/tools');
        const toolNames = Array.isArray(toolsList.json?.tools) ? toolsList.json.tools.map((tool) => tool.name) : [];
        report(
            'GET /tools lists the built-in Pi micro-tools',
            toolsList.status === 200 &&
                toolNames.includes('roll_dice') &&
                toolNames.includes('update_state') &&
                toolNames.includes('recall_chat') &&
                toolNames.includes('calc'),
            `${toolNames.length} tools`,
        );

        const toolResultUnknown = await request(
            `/api/v1/generation/${encode('__no_such_generation__')}/tool-result`,
            {
                method: 'POST',
                body: JSON.stringify({ call_id: 'call_1', ok: true, content: 'ok' }),
            },
        );
        const toolResultUnknownProblem = expectError(toolResultUnknown, 404, 'not_found');
        report(
            'POST /generation/{id}/tool-result for an unknown id → 404 not_found',
            !toolResultUnknownProblem,
            toolResultUnknownProblem ?? '',
        );

        const assistantCardBefore = await request(`/api/v1/characters/${encode('__assistant__.png')}`);
        const assistantExisted = assistantCardBefore.status === 200;
        const ensuredAssistant = await request('/api/v1/assistant/ensure', {
            method: 'POST',
            body: JSON.stringify({
                create_chat: true,
                title: 'Smoke Topic',
                system_prompt: 'You are a smoke-test assistant.',
            }),
        });
        const ensuredCharacter = ensuredAssistant.json?.character;
        if (typeof ensuredCharacter?.name === 'string') smoke.assistantName = ensuredCharacter.name;
        if (typeof ensuredAssistant.json?.chat === 'string') smoke.assistantChat = ensuredAssistant.json.chat;
        smoke.assistantCharacterCreated =
            !assistantExisted &&
            ensuredAssistant.status === 200 &&
            ensuredCharacter?.avatar === '__assistant__.png';
        report(
            'POST /assistant/ensure creates the built-in assistant and a topic chat',
            ensuredAssistant.status === 200 &&
                ensuredCharacter?.avatar === '__assistant__.png' &&
                typeof ensuredCharacter?.name === 'string' &&
                Array.isArray(ensuredCharacter?.tags) &&
                ensuredAssistant.json?.system_prompt === 'You are a smoke-test assistant.' &&
                typeof smoke.assistantChat === 'string' &&
                smoke.assistantChat.endsWith('.jsonl'),
            `chat ${String(smoke.assistantChat ?? '?')}`,
        );

        if (smoke.assistantChat) {
            const patchedTopic = await request('/api/v1/assistant/topic', {
                method: 'PATCH',
                body: JSON.stringify({
                    character: smoke.assistantName,
                    chat: smoke.assistantChat,
                    title: 'Smoke Topic Renamed',
                }),
            });
            report(
                'PATCH /assistant/topic updates the topic title and keeps the prompt',
                patchedTopic.status === 200 &&
                    patchedTopic.json?.character === smoke.assistantName &&
                    patchedTopic.json?.chat === smoke.assistantChat &&
                    patchedTopic.json?.title === 'Smoke Topic Renamed' &&
                    patchedTopic.json?.system_prompt === 'You are a smoke-test assistant.',
                patchedTopic.status === 200
                    ? `title=${String(patchedTopic.json?.title)}`
                    : `HTTP ${patchedTopic.status} ${patchedTopic.text.slice(0, 120)}`,
            );

            const stateQuery = `character=${encode(smoke.assistantName)}&chat=${encode(smoke.assistantChat)}`;
            const initialState = await request(`/api/v1/interactive/state?${stateQuery}`);
            report(
                'GET /interactive/state returns the initial interactive state',
                initialState.status === 200 &&
                    typeof initialState.json?.version === 'number' &&
                    typeof initialState.json?.state === 'object' &&
                    initialState.json?.reaction_mode === 'queue',
                `v${String(initialState.json?.version ?? '?')}`,
            );

            const patchedState = await request('/api/v1/interactive/state', {
                method: 'PATCH',
                body: JSON.stringify({
                    character: smoke.assistantName,
                    chat: smoke.assistantChat,
                    patch: { hp: 12, location: '黑森林' },
                    reason: 'smoke init',
                    source: 'smoke',
                }),
            });
            report(
                'PATCH /interactive/state applies a merge patch and bumps the version',
                patchedState.status === 200 &&
                    typeof patchedState.json?.version === 'number' &&
                    patchedState.json.version >= 1 &&
                    patchedState.json?.state?.hp === 12 &&
                    patchedState.json?.state?.location === '黑森林',
                `v${String(patchedState.json?.version ?? '?')}`,
            );

            const widgetCards = await request(`/api/v1/interactive/cards?${stateQuery}`);
            const cards = Array.isArray(widgetCards.json?.cards) ? widgetCards.json.cards : [];
            report(
                'GET /interactive/cards maps the live state into native cards',
                widgetCards.status === 200 &&
                    typeof widgetCards.json?.version === 'number' &&
                    typeof widgetCards.json?.pending_event_count === 'number' &&
                    cards.length >= 1 &&
                    cards.every(
                        (card) =>
                            typeof card?.id === 'string' &&
                            typeof card?.kind === 'string' &&
                            typeof card?.title === 'string' &&
                            typeof card?.version === 'number' &&
                            Array.isArray(card?.badges) &&
                            Array.isArray(card?.rows) &&
                            Array.isArray(card?.actions),
                    ) &&
                    cards.some((card) => card.kind === 'stats'),
                `${cards.length} cards, v${String(widgetCards.json?.version ?? '?')}`,
            );

            const diceEvent = await request('/api/v1/dice/roll', {
                method: 'POST',
                body: JSON.stringify({
                    formula: '2d20kh1+5',
                    label: 'Smoke Event Check',
                    dc: 15,
                    character: smoke.assistantName,
                    chat: smoke.assistantChat,
                    record_event: true,
                }),
            });
            report(
                'POST /dice/roll with record_event appends a widget event',
                diceEvent.status === 200 &&
                    typeof diceEvent.json?.widget_event?.id === 'string' &&
                    diceEvent.json.widget_event.source === 'dice' &&
                    diceEvent.json.widget_event.event === 'dice_rolled' &&
                    diceEvent.json.widget_event.consumed === false,
                `event ${String(diceEvent.json?.widget_event?.id ?? '?')}`,
            );

            const recordedEvent = await request('/api/v1/interactive/events', {
                method: 'POST',
                body: JSON.stringify({
                    character: smoke.assistantName,
                    chat: smoke.assistantChat,
                    source: 'smoke',
                    event: 'clicked',
                    summary: 'Smoke widget click',
                    state_patch: { clicks: 1 },
                }),
            });
            const recordedEventId = recordedEvent.json?.event?.id ?? null;
            report(
                'POST /interactive/events records a widget event and applies its patch',
                recordedEvent.status === 200 &&
                    typeof recordedEventId === 'string' &&
                    recordedEvent.json?.effective_reaction === 'queue' &&
                    recordedEvent.json?.state?.state?.clicks === 1,
                `event ${String(recordedEventId ?? '?')}`,
            );

            const pendingEvents = await request(`/api/v1/interactive/events?${stateQuery}&pending_only=true`);
            report(
                'GET /interactive/events lists pending widget events',
                pendingEvents.status === 200 &&
                    pendingEvents.json?.reaction_mode === 'queue' &&
                    Array.isArray(pendingEvents.json?.events) &&
                    pendingEvents.json.events.some((event) => event.id === recordedEventId) &&
                    pendingEvents.json.events.every((event) => event.consumed === false),
                `${pendingEvents.json?.events?.length ?? '?'} pending`,
            );

            const consumedEvents = await request('/api/v1/interactive/events/consume', {
                method: 'POST',
                body: JSON.stringify({
                    character: smoke.assistantName,
                    chat: smoke.assistantChat,
                    event_ids: recordedEventId ? [recordedEventId] : [],
                }),
            });
            report(
                'POST /interactive/events/consume marks matching events consumed',
                consumedEvents.status === 200 &&
                    Array.isArray(consumedEvents.json?.consumed) &&
                    consumedEvents.json.consumed.some((event) => event.id === recordedEventId) &&
                    typeof consumedEvents.json?.remaining_pending === 'number',
                `remaining ${String(consumedEvents.json?.remaining_pending ?? '?')}`,
            );

            const rolledBackState = await request('/api/v1/interactive/state/rollback', {
                method: 'POST',
                body: JSON.stringify({
                    character: smoke.assistantName,
                    chat: smoke.assistantChat,
                    target_version: 1,
                }),
            });
            report(
                'POST /interactive/state/rollback restores a prior snapshot',
                rolledBackState.status === 200 &&
                    rolledBackState.json?.version === 1 &&
                    rolledBackState.json?.state?.hp === 12 &&
                    rolledBackState.json?.state?.clicks === undefined,
                `v${String(rolledBackState.json?.version ?? '?')}`,
            );

            const recallSearch = await request('/api/v1/interactive/recall', {
                method: 'POST',
                body: JSON.stringify({
                    character: smoke.assistantName,
                    chat: smoke.assistantChat,
                    query: 'smoke topic',
                    limit: 3,
                }),
            });
            report(
                'POST /interactive/recall searches chat history',
                recallSearch.status === 200 && Array.isArray(recallSearch.json?.hits),
                `${recallSearch.json?.hits?.length ?? '?'} hits`,
            );
        } else {
            report('PATCH /assistant/topic updates the topic title and keeps the prompt', false, 'ensure did not return a chat');
            report('GET /interactive/state returns the initial interactive state', false, 'ensure did not return a chat');
            report('PATCH /interactive/state applies a merge patch and bumps the version', false, 'ensure did not return a chat');
            report('GET /interactive/cards maps the live state into native cards', false, 'ensure did not return a chat');
            report('POST /dice/roll with record_event appends a widget event', false, 'ensure did not return a chat');
            report('POST /interactive/events records a widget event and applies its patch', false, 'ensure did not return a chat');
            report('GET /interactive/events lists pending widget events', false, 'ensure did not return a chat');
            report('POST /interactive/events/consume marks matching events consumed', false, 'ensure did not return a chat');
            report('POST /interactive/state/rollback restores a prior snapshot', false, 'ensure did not return a chat');
            report('POST /interactive/recall searches chat history', false, 'ensure did not return a chat');
        }

        // Wave C: groups CRUD, quick replies CRUD, chat search, multi-model
        // compare, character create/export and prompt token breakdown.
        const createdGroup = await request('/api/v1/groups', {
            method: 'POST',
            body: JSON.stringify({
                name: 'Smoke Group',
                members: [],
                description: 'temporary smoke group',
                activation_strategy: 2,
                allow_self_responses: true,
                fav: false,
            }),
        });
        if (typeof createdGroup.json?.id === 'string') smoke.groupId = createdGroup.json.id;
        report(
            'POST /groups creates a temporary group',
            createdGroup.status === 200 &&
                typeof createdGroup.json?.id === 'string' &&
                createdGroup.json?.name === 'Smoke Group' &&
                createdGroup.json?.activation_strategy === 2 &&
                createdGroup.json?.allow_self_responses === true &&
                createdGroup.json?.description === 'temporary smoke group',
            `id ${String(createdGroup.json?.id ?? '?')}`,
        );
        if (smoke.groupId) {
            const updatedGroup = await request(`/api/v1/groups/${encode(smoke.groupId)}`, {
                method: 'PUT',
                body: JSON.stringify({ name: 'Smoke Group Updated', fav: true, members: ['a.png'] }),
            });
            report(
                'PUT /groups/{id} updates the temporary group',
                updatedGroup.status === 200 &&
                    updatedGroup.json?.id === smoke.groupId &&
                    updatedGroup.json?.name === 'Smoke Group Updated' &&
                    updatedGroup.json?.fav === true &&
                    Array.isArray(updatedGroup.json?.members) &&
                    updatedGroup.json.members.includes('a.png'),
                `name ${String(updatedGroup.json?.name ?? '?')}`,
            );
            const deletedGroup = await request(`/api/v1/groups/${encode(smoke.groupId)}`, { method: 'DELETE' });
            const deletedGroupId = smoke.groupId;
            if (deletedGroup.status === 200 && deletedGroup.json?.deleted === true) smoke.groupId = null;
            report(
                'DELETE /groups/{id} removes the temporary group',
                deletedGroup.status === 200 &&
                    deletedGroup.json?.deleted === true &&
                    (await request(`/api/v1/groups/${encode(deletedGroupId)}`)).status === 404,
                `deleted=${String(deletedGroup.json?.deleted)}`,
            );
        } else {
            report('PUT /groups/{id} updates the temporary group', false, 'group was not created');
            report('DELETE /groups/{id} removes the temporary group', false, 'group was not created');
        }

        const quickReplyName = 'Smoke Quick Replies';
        const savedQuickReply = await request(`/api/v1/quick-replies/${encode(quickReplyName)}`, {
            method: 'PUT',
            body: JSON.stringify({
                qr_list: [{ id: 0, label: 'Hello', title: 'Greet', message: 'Hello from smoke', icon: '👋' }],
                disableSend: true,
            }),
        });
        if (savedQuickReply.status === 200) smoke.quickReplyName = quickReplyName;
        report(
            'PUT /quick-replies/{name} saves a quick reply set',
            savedQuickReply.status === 200 &&
                savedQuickReply.json?.name === quickReplyName &&
                Array.isArray(savedQuickReply.json?.qr_list) &&
                savedQuickReply.json.qr_list[0]?.label === 'Hello' &&
                savedQuickReply.json.qr_list[0]?.message === 'Hello from smoke',
            savedQuickReply.status === 200 ? `items ${savedQuickReply.json?.qr_list?.length ?? '?'}` : `HTTP ${savedQuickReply.status}`,
        );
        const listedQuickReplies = await request('/api/v1/quick-replies');
        report(
            'GET /quick-replies lists the saved set',
            listedQuickReplies.status === 200 &&
                Array.isArray(listedQuickReplies.json?.sets) &&
                listedQuickReplies.json.sets.some((set) => set.name === quickReplyName && set.qr_list?.[0]?.label === 'Hello'),
            `${listedQuickReplies.json?.sets?.length ?? '?'} sets`,
        );
        if (smoke.quickReplyName) {
            const deletedQuickReply = await request(`/api/v1/quick-replies/${encode(smoke.quickReplyName)}`, { method: 'DELETE' });
            if (deletedQuickReply.status === 200 && deletedQuickReply.json?.deleted === true) smoke.quickReplyName = null;
            report(
                'DELETE /quick-replies/{name} removes the temporary set',
                deletedQuickReply.status === 200 && deletedQuickReply.json?.deleted === true,
                `deleted=${String(deletedQuickReply.json?.deleted)}`,
            );
        } else {
            report('DELETE /quick-replies/{name} removes the temporary set', false, 'quick reply set was not saved');
        }

        const cardName = `SmokeWaveC-${Date.now()}`;
        const createdCard = await request('/api/v1/characters', {
            method: 'POST',
            body: JSON.stringify({
                name: cardName,
                description: 'Temporary Wave C card',
                first_mes: 'Hello from a searchable smoke greeting.',
                tags: ['smoke'],
                alternate_greetings: ['Alternate smoke greeting.'],
            }),
        });
        if (createdCard.status === 200 && createdCard.json?.name === cardName) smoke.cardName = cardName;
        report(
            'POST /characters creates a temporary character card',
            createdCard.status === 200 &&
                createdCard.json?.name === cardName &&
                createdCard.json?.description === 'Temporary Wave C card' &&
                createdCard.json?.first_mes === 'Hello from a searchable smoke greeting.' &&
                Array.isArray(createdCard.json?.alternate_greetings) &&
                createdCard.json.alternate_greetings.includes('Alternate smoke greeting.'),
            createdCard.status === 200 ? `avatar ${String(createdCard.json?.avatar ?? '?')}` : `HTTP ${createdCard.status}`,
        );

        if (smoke.cardName) {
            const exportJson = await request(`/api/v1/characters/${encode(smoke.cardName)}/export`);
            const exportJsonType = exportJson.headers.get('content-type') ?? '';
            const exportJsonDisposition = exportJson.headers.get('content-disposition') ?? '';
            report(
                'GET /characters/{name}/export returns the JSON card as an attachment',
                exportJson.status === 200 &&
                    exportJsonType.startsWith('application/json') &&
                    exportJsonDisposition.includes('attachment') &&
                    exportJsonDisposition.includes('.json') &&
                    exportJson.json !== null,
                `${exportJsonType}, ${exportJsonDisposition.slice(0, 48)}`,
            );
            const exportPng = await request(`/api/v1/characters/${encode(smoke.cardName)}/export?format=png`);
            const exportPngType = exportPng.headers.get('content-type') ?? '';
            const exportPngDisposition = exportPng.headers.get('content-disposition') ?? '';
            report(
                'GET /characters/{name}/export?format=png returns a PNG attachment',
                exportPng.status === 200 &&
                    exportPngType.startsWith('image/png') &&
                    exportPngDisposition.includes('attachment') &&
                    exportPngDisposition.includes('.png'),
                `${exportPngType}, ${exportPngDisposition.slice(0, 48)}`,
            );

            const createdChat = await request(`/api/v1/chats/${encode(smoke.cardName)}`, {
                method: 'POST',
                body: JSON.stringify({ file_name: 'smoke-search.jsonl', greeting: 'Hello from a searchable smoke greeting.' }),
            });
            if (createdChat.status === 200 && typeof createdChat.json?.file_name === 'string') {
                smoke.cardChat = createdChat.json.file_name;
            }
            report(
                'POST /chats/{character} creates a chat for the temporary card',
                createdChat.status === 200 && typeof smoke.cardChat === 'string',
                `chat ${String(smoke.cardChat ?? '?')}`,
            );

            if (smoke.cardChat) {
                const searched = await request('/api/v1/search/chats', {
                    method: 'POST',
                    body: JSON.stringify({ query: 'searchable', character: smoke.cardName, chat: smoke.cardChat, limit: 5 }),
                });
                report(
                    'POST /search/chats finds a match inside the newest message',
                    searched.status === 200 &&
                        searched.json?.scanned_chats === 1 &&
                        Array.isArray(searched.json?.hits) &&
                        searched.json.hits.some(
                            (hit) =>
                                hit.character === smoke.cardName &&
                                hit.chat === smoke.cardChat &&
                                typeof hit.message_index === 'number' &&
                                typeof hit.excerpt === 'string' &&
                                hit.excerpt.includes('searchable') &&
                                typeof hit.score === 'number',
                        ),
                    `${searched.json?.hits?.length ?? '?'} hits across ${searched.json?.scanned_chats ?? '?'} chats`,
                );

                const chatPath = `/api/v1/chats/${encode(smoke.cardName)}/${encode(smoke.cardChat)}`;
                const savedForCheckpoint = await request(chatPath, {
                    method: 'PUT',
                    body: JSON.stringify({
                        messages: [
                            { name: smoke.cardName, is_user: false, mes: 'Hello from a searchable smoke greeting.' },
                            { name: 'Smoke User', is_user: true, mes: 'Checkpoint probe message one.' },
                            { name: smoke.cardName, is_user: false, mes: 'Checkpoint probe message two.' },
                        ],
                    }),
                });
                report(
                    'PUT /chats/{character}/{file} saves three messages and returns chat_hash',
                    savedForCheckpoint.status === 200 &&
                        savedForCheckpoint.json?.saved === true &&
                        typeof savedForCheckpoint.json?.chat_hash === 'string' &&
                        savedForCheckpoint.json.chat_hash.length > 0,
                    `hash ${String(savedForCheckpoint.json?.chat_hash ?? '?').slice(0, 12)}`,
                );
                const checkpointed = await request('/api/v1/chats/checkpoint', {
                    method: 'POST',
                    body: JSON.stringify({
                        character: smoke.cardName,
                        chat_file: smoke.cardChat,
                        keep_until_index: 1,
                        save_branch: true,
                        branch_label: 'smoke branch',
                    }),
                });
                const branchFile = typeof checkpointed.json?.branch_file === 'string' ? checkpointed.json.branch_file : null;
                report(
                    'POST /chats/checkpoint rolls back to keep_until_index and saves a branch copy',
                    checkpointed.status === 200 &&
                        checkpointed.json?.restored === true &&
                        checkpointed.json?.character === smoke.cardName &&
                        checkpointed.json?.chat_file === smoke.cardChat &&
                        checkpointed.json?.remaining_messages === 2 &&
                        typeof checkpointed.json?.chat_hash === 'string' &&
                        checkpointed.json.chat_hash.length > 0 &&
                        branchFile !== null &&
                        branchFile.includes('#branch-') &&
                        branchFile.endsWith('.jsonl'),
                    checkpointed.status === 200
                        ? `remaining ${String(checkpointed.json?.remaining_messages ?? '?')}, branch ${String(branchFile ?? '?')}`
                        : `HTTP ${checkpointed.status} ${checkpointed.text.slice(0, 120)}`,
                );
                if (branchFile) {
                    const branchChat = await request(
                        `/api/v1/chats/${encode(smoke.cardName)}/${encode(branchFile)}`,
                    );
                    report(
                        'POST /chats/checkpoint branch keeps the full pre-rollback chat',
                        branchChat.status === 200 &&
                            Array.isArray(branchChat.json?.messages) &&
                            branchChat.json.messages.length === 3 &&
                            branchChat.json.messages[2]?.mes === 'Checkpoint probe message two.',
                        `${branchChat.json?.messages?.length ?? '?'} messages`,
                    );
                    await request(`/api/v1/chats/${encode(smoke.cardName)}/${encode(branchFile)}`, {
                        method: 'DELETE',
                    });
                } else {
                    report('POST /chats/checkpoint branch keeps the full pre-rollback chat', false, 'checkpoint did not return a branch_file');
                }
                const afterCheckpoint = await request(chatPath);
                report(
                    'GET /chats/{character}/{file} after checkpoint returns the truncated chat',
                    afterCheckpoint.status === 200 &&
                        Array.isArray(afterCheckpoint.json?.messages) &&
                        afterCheckpoint.json.messages.length === 2 &&
                        afterCheckpoint.json.messages[1]?.mes === 'Checkpoint probe message one.' &&
                        afterCheckpoint.json?.chat_hash === checkpointed.json?.chat_hash,
                    `${afterCheckpoint.json?.messages?.length ?? '?'} messages`,
                );

                const compareProfiles = [];
                for (const [suffix, model] of [['A', 'smoke-compare-a'], ['B', 'smoke-compare-b']]) {
                    const createdCompareProfile = await request('/api/v1/connections/profiles', {
                        method: 'POST',
                        body: JSON.stringify({
                            name: `Smoke Compare ${suffix}`,
                            format: 'openai_compat',
                            url: 'http://127.0.0.1:9/v1',
                            model,
                        }),
                    });
                    if (typeof createdCompareProfile.json?.profile?.id === 'string') {
                        compareProfiles.push(createdCompareProfile.json.profile);
                        smoke.compareProfileIds.push(createdCompareProfile.json.profile.id);
                    }
                }
                const compareTooFew = await request('/api/v1/generation/compare', {
                    method: 'POST',
                    body: JSON.stringify({
                        character: smoke.cardName,
                        chat: smoke.cardChat,
                        profile_ids: compareProfiles.slice(0, 1).map((profile) => profile.id),
                    }),
                });
                const compareTooFewProblem = expectError(compareTooFew, 400, 'bad_request');
                report('POST /generation/compare with one profile → 400 bad_request', !compareTooFewProblem, compareTooFewProblem ?? '');
                if (compareProfiles.length === 2) {
                    const compareMissing = await request('/api/v1/generation/compare', {
                        method: 'POST',
                        body: JSON.stringify({
                            character: smoke.cardName,
                            chat: smoke.cardChat,
                            profile_ids: [compareProfiles[0].id, '__no_such_profile__'],
                        }),
                    });
                    const compareMissingProblem = expectError(compareMissing, 404, 'not_found');
                    report('POST /generation/compare with an unknown profile → 404 not_found', !compareMissingProblem, compareMissingProblem ?? '');
                    const compared = await request('/api/v1/generation/compare', {
                        method: 'POST',
                        body: JSON.stringify({
                            character: smoke.cardName,
                            chat: smoke.cardChat,
                            profile_ids: compareProfiles.map((profile) => profile.id),
                        }),
                    });
                    const items = Array.isArray(compared.json?.items) ? compared.json.items : [];
                    for (const item of items) {
                        if (typeof item.generation_id === 'string') smoke.compareGenerations.push(item.generation_id);
                    }
                    report(
                        'POST /generation/compare starts one quiet stream per profile',
                        compared.status === 200 &&
                            items.length === 2 &&
                            new Set(items.map((item) => item.generation_id)).size === 2 &&
                            items[0]?.profile_id !== items[1]?.profile_id &&
                            items.every((item) => typeof item.stream_id === 'string' && item.stream_id === item.generation_id && typeof item.model === 'string' && item.model.startsWith('smoke-compare-')),
                        `${items.length} items`,
                    );
                    for (const generationId of smoke.compareGenerations) {
                        await request('/api/v1/generation/abort', { method: 'POST', body: JSON.stringify({ generation_id: generationId }) });
                    }
                    smoke.compareGenerations = [];
                } else {
                    report('POST /generation/compare with an unknown profile → 404 not_found', false, 'compare profiles were not created');
                    report('POST /generation/compare starts one quiet stream per profile', false, 'compare profiles were not created');
                }
                for (const profile of compareProfiles) {
                    const deletedCompareProfile = await request(`/api/v1/connections/profiles/${encode(profile.id)}`, { method: 'DELETE' });
                    if (deletedCompareProfile.status === 200) {
                        smoke.compareProfileIds = smoke.compareProfileIds.filter((id) => id !== profile.id);
                    }
                }

                // Wave D: cold backups and Cherry Studio import.
                const createdBackup = await request('/api/v1/backups/create', {
                    method: 'POST',
                    body: JSON.stringify({
                        scope: 'chat',
                        character: smoke.cardName,
                        chat_file: smoke.cardChat,
                        target: `${smoke.cardName}/${smoke.cardChat}`,
                        reason: 'smoke',
                    }),
                });
                const backupId = typeof createdBackup.json?.id === 'string' ? createdBackup.json.id : null;
                if (backupId) smoke.backupIds.push(backupId);
                report(
                    'POST /backups/create snapshots the temporary chat',
                    createdBackup.status === 200 &&
                        typeof backupId === 'string' &&
                        createdBackup.json?.scope === 'chat' &&
                        createdBackup.json?.character === smoke.cardName &&
                        createdBackup.json?.chat_file === smoke.cardChat &&
                        createdBackup.json?.target === `${smoke.cardName}/${smoke.cardChat}` &&
                        createdBackup.json?.reason === 'smoke' &&
                        typeof createdBackup.json?.size_bytes === 'number',
                    createdBackup.status === 200 ? `id ${String(backupId ?? '?')}` : `HTTP ${createdBackup.status}`,
                );
                if (backupId) {
                    const listedBackups = await request('/api/v1/backups?scope=chat');
                    report(
                        'GET /backups lists the new chat backup',
                        listedBackups.status === 200 &&
                            Array.isArray(listedBackups.json?.backups) &&
                            listedBackups.json.backups.some(
                                (item) =>
                                    item.id === backupId &&
                                    item.scope === 'chat' &&
                                    item.character === smoke.cardName &&
                                    item.chat_file === smoke.cardChat,
                            ),
                        `${listedBackups.json?.backups?.length ?? '?'} chat backups`,
                    );
                    const previewedBackup = await request(`/api/v1/backups/preview?backup_id=${encode(backupId)}`);
                    report(
                        'GET /backups/preview returns recent chat backup messages',
                        previewedBackup.status === 200 &&
                            previewedBackup.json?.backup_id === backupId &&
                            typeof previewedBackup.json?.message_count === 'number' &&
                            previewedBackup.json.message_count >= 1 &&
                            Array.isArray(previewedBackup.json?.messages) &&
                            previewedBackup.json.messages.length >= 1 &&
                            typeof previewedBackup.json.messages[0]?.mes === 'string' &&
                            typeof previewedBackup.json?.snippet === 'string',
                        `${previewedBackup.json?.message_count ?? '?'} messages, preview ${previewedBackup.json?.messages?.length ?? '?'}`,
                    );
                    const restoredBackup = await request('/api/v1/backups/restore', {
                        method: 'POST',
                        body: JSON.stringify({ backup_id: backupId, safety_backup: true }),
                    });
                    const safetyBackupId =
                        typeof restoredBackup.json?.safety_backup_id === 'string'
                            ? restoredBackup.json.safety_backup_id
                            : null;
                    if (safetyBackupId) smoke.backupIds.push(safetyBackupId);
                    report(
                        'POST /backups/restore restores the snapshot and writes a safety backup',
                        restoredBackup.status === 200 &&
                            restoredBackup.json?.restored === true &&
                            restoredBackup.json?.backup_id === backupId &&
                            typeof safetyBackupId === 'string' &&
                            safetyBackupId !== backupId &&
                            restoredBackup.json?.target === `${smoke.cardName}/${smoke.cardChat}`,
                        `safety ${String(safetyBackupId ?? '?')}`,
                    );
                    const deleteIds = [backupId, safetyBackupId].filter((id) => typeof id === 'string');
                    const deleteResults = [];
                    for (const id of deleteIds) {
                        const deleted = await request(`/api/v1/backups/${encode(id)}`, { method: 'DELETE' });
                        if (deleted.status === 200 && deleted.json?.deleted === true) {
                            smoke.backupIds = smoke.backupIds.filter((pending) => pending !== id);
                        }
                        deleteResults.push({ id, deleted });
                    }
                    const backupsAfterDelete = await request('/api/v1/backups?scope=chat');
                    report(
                        'DELETE /backups/{backup_id} removes the backup and its safety copy',
                        deleteResults.length >= 2 &&
                            deleteResults.every(
                                ({ id, deleted }) =>
                                    deleted.status === 200 &&
                                    deleted.json?.deleted === true &&
                                    deleted.json?.backup_id === id,
                            ) &&
                            backupsAfterDelete.status === 200 &&
                            Array.isArray(backupsAfterDelete.json?.backups) &&
                            backupsAfterDelete.json.backups.every((item) => !deleteIds.includes(item.id)),
                        deleteResults.map(({ id, deleted }) => `${id}:${deleted.status}`).join(', '),
                    );
                } else {
                    report('GET /backups lists the new chat backup', false, 'backup was not created');
                    report('GET /backups/preview returns recent chat backup messages', false, 'backup was not created');
                    report('POST /backups/restore restores the snapshot and writes a safety backup', false, 'backup was not created');
                    report('DELETE /backups/{backup_id} removes the backup and its safety copy', false, 'backup was not created');
                }

                const cherryExport = {
                    topics: [
                        {
                            id: `smoke-topic-${Date.now()}`,
                            name: 'Smoke Cherry Topic',
                            assistantName: 'Cherry Smoke Assistant',
                            messages: [
                                { role: 'user', content: 'Hello Cherry' },
                                { role: 'assistant', content: 'Hi from Cherry' },
                            ],
                        },
                    ],
                };
                const cherryDry = await request('/api/v1/import/cherry-studio', {
                    method: 'POST',
                    body: JSON.stringify({ data: cherryExport, dry_run: true, target_character: smoke.cardName }),
                });
                const dryItem = cherryDry.json?.items?.[0];
                report(
                    'POST /import/cherry-studio dry_run previews without writing',
                    cherryDry.status === 200 &&
                        cherryDry.json?.dry_run === true &&
                        cherryDry.json?.assistants_imported === 1 &&
                        cherryDry.json?.chats_imported === 1 &&
                        cherryDry.json?.messages_imported === 2 &&
                        Array.isArray(cherryDry.json?.items) &&
                        dryItem?.assistant_name === 'Cherry Smoke Assistant' &&
                        dryItem?.character_name === smoke.cardName &&
                        dryItem?.message_count === 2 &&
                        typeof dryItem?.chat_file === 'string' &&
                        dryItem.chat_file.endsWith('.jsonl'),
                    cherryDry.status === 200
                        ? `${cherryDry.json?.chats_imported ?? '?'} topics, ${cherryDry.json?.messages_imported ?? '?'} messages`
                        : `HTTP ${cherryDry.status} ${cherryDry.text.slice(0, 120)}`,
                );
                const cherryReal = await request('/api/v1/import/cherry-studio', {
                    method: 'POST',
                    body: JSON.stringify({ data: cherryExport, dry_run: false, target_character: smoke.cardName }),
                });
                const realItem = cherryReal.json?.items?.[0];
                const cherryChatFile = typeof realItem?.chat_file === 'string' ? realItem.chat_file : null;
                report(
                    'POST /import/cherry-studio writes the imported topic as a chat',
                    cherryReal.status === 200 &&
                        cherryReal.json?.dry_run === false &&
                        cherryReal.json?.chats_imported === 1 &&
                        cherryReal.json?.messages_imported === 2 &&
                        realItem?.assistant_name === 'Cherry Smoke Assistant' &&
                        realItem?.character_name === smoke.cardName &&
                        typeof cherryChatFile === 'string' &&
                        cherryChatFile.endsWith('.jsonl'),
                    cherryReal.status === 200
                        ? `chat ${String(cherryChatFile ?? '?')}`
                        : `HTTP ${cherryReal.status} ${cherryReal.text.slice(0, 120)}`,
                );
                if (cherryChatFile) {
                    const cherryRepeat = await request('/api/v1/import/cherry-studio', {
                        method: 'POST',
                        body: JSON.stringify({ data: cherryExport, dry_run: false, target_character: smoke.cardName }),
                    });
                    const repeatItem = cherryRepeat.json?.items?.[0];
                    report(
                        'POST /import/cherry-studio re-import skips existing topics by default',
                        cherryRepeat.status === 200 &&
                            cherryRepeat.json?.chats_imported === 0 &&
                            cherryRepeat.json?.skipped_chats === 1 &&
                            cherryRepeat.json?.updated_chats === 0 &&
                            cherryRepeat.json?.messages_imported === 0 &&
                            repeatItem?.action === 'skipped' &&
                            repeatItem?.chat_file === cherryChatFile,
                        cherryRepeat.status === 200
                            ? `skipped ${String(cherryRepeat.json?.skipped_chats ?? '?')}, imported ${String(cherryRepeat.json?.chats_imported ?? '?')}`
                            : `HTTP ${cherryRepeat.status} ${cherryRepeat.text.slice(0, 120)}`,
                    );
                    const importedChat = await request(
                        `/api/v1/chats/${encode(smoke.cardName)}/${encode(cherryChatFile)}`,
                    );
                    report(
                        'Cherry Studio import persisted the imported messages',
                        importedChat.status === 200 &&
                            Array.isArray(importedChat.json?.messages) &&
                            importedChat.json.messages.length === 2 &&
                            importedChat.json.messages[0]?.mes === 'Hello Cherry' &&
                            importedChat.json.messages[1]?.mes === 'Hi from Cherry',
                        `${importedChat.json?.messages?.length ?? '?'} messages`,
                    );
                    await request(`/api/v1/chats/${encode(smoke.cardName)}/${encode(cherryChatFile)}`, {
                        method: 'DELETE',
                    });
                } else {
                    report('POST /import/cherry-studio re-import skips existing topics by default', false, 'import did not return a chat_file');
                    report('Cherry Studio import persisted the imported messages', false, 'import did not return a chat_file');
                }
            } else {
                report('POST /search/chats finds a match inside the newest message', false, 'chat was not created');
                for (const failedName of [
                    'POST /backups/create snapshots the temporary chat',
                    'GET /backups lists the new chat backup',
                    'GET /backups/preview returns recent chat backup messages',
                    'POST /backups/restore restores the snapshot and writes a safety backup',
                    'DELETE /backups/{backup_id} removes the backup and its safety copy',
                    'POST /import/cherry-studio dry_run previews without writing',
                    'POST /import/cherry-studio writes the imported topic as a chat',
                    'Cherry Studio import persisted the imported messages',
                ]) {
                    report(failedName, false, 'chat was not created');
                }
            }
        } else {
            report('GET /characters/{name}/export returns the JSON card as an attachment', false, 'card was not created');
            report('GET /characters/{name}/export?format=png returns a PNG attachment', false, 'card was not created');
            report('POST /chats/{character} creates a chat for the temporary card', false, 'card was not created');
            report('POST /search/chats finds a match inside the newest message', false, 'card was not created');
            report('POST /generation/compare with one profile → 400 bad_request', false, 'card was not created');
            report('POST /generation/compare with an unknown profile → 404 not_found', false, 'card was not created');
            report('POST /generation/compare starts one quiet stream per profile', false, 'card was not created');
        }
    } finally {
        const cleanupProblems = [];
        if (smoke.profileId) {
            const deleted = await request(`/api/v1/connections/profiles/${encode(smoke.profileId)}`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`profile delete HTTP ${deleted.status}`);
            smoke.profileId = null;
        }
        if (smoke.secretId) {
            const deleted = await request(`/api/v1/secrets/${encode('api_key_custom')}/${encode(smoke.secretId)}`, {
                method: 'DELETE',
            });
            if (deleted.status !== 200) cleanupProblems.push(`secret delete HTTP ${deleted.status}`);
            smoke.secretId = null;
        }
        if (smoke.extensionId) {
            const deleted = await request(`/api/v1/extensions/${encode(smoke.extensionId)}`, {
                method: 'DELETE',
            });
            if (deleted.status !== 200) cleanupProblems.push(`extension delete HTTP ${deleted.status}`);
            smoke.extensionId = null;
        }
        for (const generationId of smoke.compareGenerations) {
            await request('/api/v1/generation/abort', { method: 'POST', body: JSON.stringify({ generation_id: generationId }) });
        }
        smoke.compareGenerations = [];
        for (const profileId of [...smoke.compareProfileIds]) {
            const deleted = await request(`/api/v1/connections/profiles/${encode(profileId)}`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`compare profile delete HTTP ${deleted.status}`);
            smoke.compareProfileIds = smoke.compareProfileIds.filter((id) => id !== profileId);
        }
        if (smoke.groupId) {
            const deleted = await request(`/api/v1/groups/${encode(smoke.groupId)}`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`group delete HTTP ${deleted.status}`);
            smoke.groupId = null;
        }
        if (smoke.quickReplyName) {
            const deleted = await request(`/api/v1/quick-replies/${encode(smoke.quickReplyName)}`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`quick reply delete HTTP ${deleted.status}`);
            smoke.quickReplyName = null;
        }
        for (const backupId of [...smoke.backupIds]) {
            const deleted = await request(`/api/v1/backups/${encode(backupId)}`, { method: 'DELETE' });
            if (deleted.status !== 200 && deleted.status !== 404) {
                cleanupProblems.push(`backup delete HTTP ${deleted.status}`);
            }
            smoke.backupIds = smoke.backupIds.filter((id) => id !== backupId);
        }
        if (smoke.cardName) {
            const deleted = await request(`/api/v1/characters/${encode(smoke.cardName)}?delete_chats=true`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`card delete HTTP ${deleted.status}`);
            smoke.cardName = null;
            smoke.cardChat = null;
        }
        if (previousActiveProfileId) {
            const reactivated = await request(`/api/v1/connections/profiles/${encode(previousActiveProfileId)}/activate`, {
                method: 'POST',
            });
            if (reactivated.status !== 200 || reactivated.json?.active_profile_id !== previousActiveProfileId) {
                cleanupProblems.push(`original profile activate HTTP ${reactivated.status}`);
            }
        }
        if (previousSettings && typeof previousSettings === 'object') {
            const restored = await request('/api/v1/settings', {
                method: 'PATCH',
                body: JSON.stringify({ patch: connectionSettingsPatch(previousSettings) }),
            });
            if (restored.status !== 200) cleanupProblems.push(`connection settings restore HTTP ${restored.status}`);
        }
        const connectionsAfter = await request('/api/v1/connections');
        if (connectionsAfter.status !== 200) {
            cleanupProblems.push(`connections after cleanup HTTP ${connectionsAfter.status}`);
        } else {
            if (connectionsAfter.json?.profiles?.some((profile) => typeof profile.name === 'string' && profile.name.startsWith('Smoke Connection'))) {
                cleanupProblems.push('smoke profile remains');
            }
            if (connectionsAfter.json?.active_profile_id !== previousActiveProfileId) {
                cleanupProblems.push(`active profile not restored: ${String(connectionsAfter.json?.active_profile_id)}`);
            }
        }
        const secretsAfterCleanup = await request('/api/v1/secrets?key=api_key_custom');
        if (secretsAfterCleanup.status !== 200) {
            cleanupProblems.push(`secrets after cleanup HTTP ${secretsAfterCleanup.status}`);
        } else if (secretsAfterCleanup.json?.items?.some((item) => item.label === 'Smoke Test')) {
            cleanupProblems.push('smoke secret remains');
        }
        if (smoke.assistantChat) {
            const deletedChat = await request(
                `/api/v1/chats/${encode(smoke.assistantName)}/${encode(smoke.assistantChat)}`,
                { method: 'DELETE' },
            );
            if (deletedChat.status !== 200) cleanupProblems.push(`assistant chat delete HTTP ${deletedChat.status}`);
        }
        if (smoke.assistantCharacterCreated) {
            const deletedCard = await request(`/api/v1/characters/${encode('__assistant__.png')}?delete_chats=true`, {
                method: 'DELETE',
            });
            if (deletedCard.status !== 200) cleanupProblems.push(`assistant card delete HTTP ${deletedCard.status}`);
        }
        const extensionsAfterCleanup = await request('/api/v1/extensions');
        if (extensionsAfterCleanup.status !== 200) {
            cleanupProblems.push(`extensions after cleanup HTTP ${extensionsAfterCleanup.status}`);
        } else if (
            extensionsAfterCleanup.json?.extensions?.some(
                (extension) => typeof extension.name === 'string' && extension.name.startsWith('Smoke Extension'),
            )
        ) {
            cleanupProblems.push('smoke extension remains');
        }
        report(
            'Wave A/B/C smoke cleanup leaves no test profile, secret, extension, group, quick reply, card, or topic chat behind',
            cleanupProblems.length === 0,
            cleanupProblems.join('; '),
        );
    }

    const events = await eventsFeedAnswers();
    report('GET /events answers as an event stream', events.ok, events.detail);

    const summary = `${results.length - failures}/${results.length} checks passed`;
    console.log(summary);
    if (args.json) {
        fs.writeFileSync(args.json, JSON.stringify({ base: BASE, at: new Date().toISOString(), results }, null, 2) + '\n');
    }
    process.exit(failures === 0 ? 0 : 1);
}

async function eventsFeedAnswers() {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 5000);
    try {
        const response = await fetch(`${BASE}/api/v1/events`, {
            headers: { accept: 'text/event-stream', ...(AUTH ? { authorization: AUTH } : {}), ...csrfHeaders() },
            signal: controller.signal,
        });
        const type = response.headers.get('content-type') ?? '';
        if (response.status !== 200 || !type.startsWith('text/event-stream')) {
            return { ok: false, detail: `HTTP ${response.status} ${type}` };
        }
        // The feed is quiet until something happens; an idle feed is fine, a
        // frame arriving right away (replayed events) is a bonus.
        const first = await Promise.race([
            response.body.getReader().read().then(
                ({ value }) => (value ? new TextDecoder().decode(value) : ''),
                () => '',
            ),
            new Promise((resolve) => setTimeout(() => resolve(''), 2000)),
        ]);
        return {
            ok: true,
            detail: first ? `${type.split(';')[0]}, first frame ${JSON.stringify(first.slice(0, 24))}` : `${type.split(';')[0]}, idle`,
        };
    } catch (error) {
        return { ok: false, detail: error.name === 'AbortError' ? 'no response within 5s' : String(error) };
    } finally {
        clearTimeout(timer);
        controller.abort();
    }
}

function csrfHeaders() {
    return { [CSRF_HEADER]: '1' };
}

const CONNECTION_SETTING_KEYS = [
    'chat_completion_source',
    'custom_api_format',
    'custom_url',
    'custom_model',
    'reverse_proxy',
    'secret_id',
    'reasoning_effort',
    'show_thoughts',
    'preset_settings_openai',
];

/** Merge patch that puts the connection-related settings keys back to the
 * snapshot captured before the smoke writes; absent keys become `null` so the
 * merge patch deletes them again. */
function connectionSettingsPatch(previous) {
    const has = (object, key) => object !== null && typeof object === 'object' && Object.prototype.hasOwnProperty.call(object, key);
    const patch = {};
    for (const key of [...CONNECTION_SETTING_KEYS, 'rusttavern_active_profile_id', 'rusttavern_connection_profiles']) {
        patch[key] = has(previous, key) ? previous[key] : null;
    }
    if (has(previous, 'oai_settings')) {
        const previousOai = has(previous, 'oai_settings') && typeof previous.oai_settings === 'object' && previous.oai_settings !== null
            ? previous.oai_settings
            : {};
        const oai = {};
        for (const key of CONNECTION_SETTING_KEYS) {
            oai[key] = has(previousOai, key) ? previousOai[key] : null;
        }
        patch.oai_settings = oai;
    } else {
        patch.oai_settings = null;
    }
    return patch;
}

main().catch((error) => {
    console.error(error);
    process.exit(2);
});
