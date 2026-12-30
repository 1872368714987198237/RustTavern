export async function checkHealth(ctx) {
    const health = await ctx.request('/api/v1/health', { csrf: false });
    ctx.report('health', health.status === 200 && health.text.trim() === 'ok', health.error ?? `HTTP ${health.status}`);
    return health.status !== 0;
}

export async function checkGzip(ctx) {
    const gzipSettings = await ctx.rawGet('/api/v1/settings', {
        accept: 'application/json',
        'accept-encoding': 'gzip',
        ...(ctx.auth ? { authorization: ctx.auth } : {}),
    });
    const gzipMagic = gzipSettings.body.length >= 2 && gzipSettings.body[0] === 0x1f && gzipSettings.body[1] === 0x8b;
    ctx.report(
        'GET /settings with Accept-Encoding: gzip returns gzip-encoded JSON',
        gzipSettings.status === 200 &&
            String(gzipSettings.headers['content-encoding'] ?? '').toLowerCase() === 'gzip' &&
            String(gzipSettings.headers['vary'] ?? '').toLowerCase().includes('accept-encoding') &&
            gzipMagic,
        `HTTP ${gzipSettings.status}, ${gzipSettings.body.length} compressed bytes`,
    );
}

export async function checkErrorContracts(ctx) {
    const unknownRoute = await ctx.request('/api/v1/nope', { csrf: false });
    ctx.report('unknown /api/v1 path is not 200', unknownRoute.status === 404, `HTTP ${unknownRoute.status}`);

    const noCsrf = await ctx.request('/api/v1/characters', { method: 'POST', csrf: false, body: '{}' });
    ctx.report('write without the CSRF header is refused', noCsrf.status === 403, `HTTP ${noCsrf.status}`);
    const withCsrf = await ctx.request('/api/v1/characters', { method: 'POST', body: '{}' });
    const withCsrfProblem = ctx.expectError(withCsrf, 400, 'bad_request');
    ctx.report('write with the CSRF header reaches the router', !withCsrfProblem, withCsrfProblem ?? `HTTP ${withCsrf.status}`);

    const badSettingsPatch = await ctx.request('/api/v1/settings', {
        method: 'PATCH',
        body: JSON.stringify({ patch: [] }),
    });
    const badSettingsPatchProblem = ctx.expectError(badSettingsPatch, 400, 'bad_request');
    ctx.report('PATCH /settings with a non-object patch → 400 bad_request', !badSettingsPatchProblem, badSettingsPatchProblem ?? '');

    const badVariablesWrite = await ctx.request('/api/v1/variables', {
        method: 'PUT',
        body: JSON.stringify({ local: { probe: 1 } }),
    });
    const badVariablesWriteProblem = ctx.expectError(badVariablesWrite, 400, 'bad_request');
    ctx.report('PUT /variables without chat locators → 400 bad_request', !badVariablesWriteProblem, badVariablesWriteProblem ?? '');
}

export async function readSettingsAndRender(ctx) {
    const settings = await ctx.request('/api/v1/settings');
    const silly = settings.json?.sillytavern;
    ctx.state.silly = silly ?? null;
    ctx.report(
        'GET /settings returns both documents and a revision',
        settings.status === 200 &&
            typeof settings.json?.rusttavern === 'object' &&
            typeof silly === 'object' &&
            typeof settings.json?.revision?.settings_hash === 'string',
        `settings hash ${String(settings.json?.revision?.settings_hash ?? '').slice(0, 12)}, ${Object.keys(silly ?? {}).length} top-level keys`,
    );

    const render = await ctx.request('/api/v1/render', {
        method: 'POST',
        body: JSON.stringify({ text: 'Hello **world** — "quoted"\n\n```html\n<html><body>card</body></html>\n```', placement: 'ai_output', depth: 0 }),
    });
    ctx.state.renderHtml = render.json?.html ?? null;
    ctx.report(
        'POST /render answers with safe HTML',
        render.status === 200 &&
            render.json?.html?.includes('<strong>world</strong>') &&
            render.json?.html?.includes('data-render="html"') &&
            Array.isArray(render.json?.runs) &&
            render.json?.rules_applied === true,
        `${render.json?.html?.length ?? 0} chars of HTML`,
    );
}

export async function readMacrosAndVariables(ctx) {
    const expanded = await ctx.request('/api/v1/macros/expand', {
        method: 'POST',
        body: JSON.stringify({ text: '{{char}} / {{user}} / {{setvar::probe::1}}{{getvar::probe}}', ...ctx.state.scope }),
    });
    ctx.report(
        'POST /macros/expand expands names and variables',
        expanded.status === 200 && typeof expanded.json?.text === 'string' && !expanded.json.text.includes('{{') && expanded.json?.variables?.global !== undefined,
        JSON.stringify(expanded.json?.text ?? expanded.text).slice(0, 60),
    );

    const variables = await ctx.request('/api/v1/variables');
    ctx.report(
        'GET /variables returns the stored variables',
        variables.status === 200 && variables.json?.global !== undefined && variables.json?.local !== undefined,
        `${Object.keys(variables.json?.global ?? {}).length} global`,
    );
}

export async function readSlash(ctx) {
    const slashCommands = await ctx.request('/api/v1/slash/commands');
    const commandNames = Array.isArray(slashCommands.json?.commands)
        ? slashCommands.json.commands.map((command) => command.name)
        : [];
    ctx.report(
        'GET /slash/commands lists the first command batch',
        slashCommands.status === 200 && commandNames.includes('hide') && commandNames.includes('setvar'),
        `${commandNames.length} commands`,
    );

    const slashPreview = await ctx.request('/api/v1/slash/execute', {
        method: 'POST',
        body: JSON.stringify({
            command: '/echo hello | /if left=1 rule=eq right=1 {: /echo ok :}',
            dry_run: true,
        }),
    });
    ctx.report(
        'POST /slash/execute dry_run previews a valid script',
        slashPreview.status === 200 && slashPreview.json?.preview?.is_valid === true,
        `${slashPreview.json?.preview?.commands?.length ?? '?'} commands parsed`,
    );
}

export async function runSearch(ctx) {
    const { smoke } = ctx;
    if (!smoke.cardChat) {
        ctx.report(
            'POST /search/chats finds a match inside the newest message',
            false,
            smoke.cardName ? 'chat was not created' : 'card was not created',
        );
        return;
    }
    const searched = await ctx.request('/api/v1/search/chats', {
        method: 'POST',
        body: JSON.stringify({ query: 'searchable', character: smoke.cardName, chat: smoke.cardChat, limit: 5 }),
    });
    ctx.report(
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
}
