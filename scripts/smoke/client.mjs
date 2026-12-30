import http from 'node:http';
import https from 'node:https';

const CSRF_HEADER = 'x-tt-invoke';

export function parseArgs(argv) {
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

export const encode = (value) => encodeURIComponent(value);

export function csrfHeaders() {
    return { [CSRF_HEADER]: '1' };
}

export function expectError(response, status, code) {
    if (response.status !== status) return `expected HTTP ${status}, got ${response.status}`;
    const actual = response.json?.error?.code;
    if (actual !== code) return `expected error code ${code}, got ${JSON.stringify(actual)}`;
    if (typeof response.json?.error?.message !== 'string' || !response.json.error.message) {
        return 'error message is missing';
    }
    return null;
}

export async function request(
    ctx,
    path,
    { method = 'GET', csrf = true, body = null, signal, headers: extraHeaders = null } = {},
) {
    const headers = { accept: 'application/json' };
    if (csrf) headers[ctx.csrfHeader] = '1';
    if (ctx.auth) headers.authorization = ctx.auth;
    if (body !== null) headers['content-type'] = 'application/json';
    if (extraHeaders) Object.assign(headers, extraHeaders);
    let response;
    try {
        response = await fetch(`${ctx.base}${path}`, { method, headers, body, signal });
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

/** Raw HTTP GET without automatic decompression, for header checks (gzip). */
export function rawGet(ctx, path, headers = {}) {
    return new Promise((resolve, reject) => {
        const url = new URL(`${ctx.base}${path}`);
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

export function report(ctx, name, passed, detail) {
    ctx.results.push({ name, passed, detail });
    if (!passed) ctx.failures++;
    console.log(`${passed ? 'PASS' : 'FAIL'}  ${name}${detail ? `  — ${detail}` : ''}`);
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
export function connectionSettingsPatch(previous) {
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

/** Shared runner context: CLI configuration, accumulated results, request
 * helpers, and the temporary-resource state that cleanup needs. */
export function createContext(argv = process.argv.slice(2)) {
    const args = parseArgs(argv);
    const base = (args.base ?? process.env.RUSTTAVERN_URL ?? 'http://127.0.0.1:8000').replace(/\/$/, '');
    const auth = args.basic ? `Basic ${Buffer.from(args.basic).toString('base64')}` : null;

    const ctx = {
        args,
        base,
        csrfHeader: CSRF_HEADER,
        auth,
        results: [],
        failures: 0,
        smoke: {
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
        },
        state: {
            characterList: [],
            firstChat: null,
            greeting: null,
            scope: {},
            silly: null,
            previousActiveProfileId: null,
            previousSettings: null,
            renderHtml: null,
        },
    };

    ctx.request = (path, options) => request(ctx, path, options);
    ctx.rawGet = (path, headers) => rawGet(ctx, path, headers);
    ctx.report = (name, passed, detail) => report(ctx, name, passed, detail);
    ctx.expectError = expectError;
    ctx.encode = encode;
    ctx.csrfHeaders = csrfHeaders;
    ctx.connectionSettingsPatch = connectionSettingsPatch;

    return ctx;
}
