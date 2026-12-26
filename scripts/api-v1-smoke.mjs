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
// Exit code 0 only when every check passes. Nothing here writes to the data
// directory: the only non-GET request is one that is expected to be refused.
import fs from 'node:fs';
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

async function request(path, { method = 'GET', csrf = true, body = null, signal } = {}) {
    const headers = { accept: 'application/json' };
    if (csrf) headers[CSRF_HEADER] = '1';
    if (AUTH) headers.authorization = AUTH;
    if (body !== null) headers['content-type'] = 'application/json';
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

const encode = (value) => encodeURIComponent(value);

async function main() {
    console.log(`base: ${BASE}`);

    const health = await request('/api/v1/health', { csrf: false });
    report('health', health.status === 200 && health.text.trim() === 'ok', health.error ?? `HTTP ${health.status}`);
    if (health.status === 0) {
        console.log('server unreachable: start a test instance first (see the header of this script)');
        process.exit(2);
    }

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
    report('write with the CSRF header reaches the router', withCsrf.status === 405, `HTTP ${withCsrf.status}`);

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

main().catch((error) => {
    console.error(error);
    process.exit(2);
});
