export async function checkErrorContracts(ctx) {
    const badPresetType = await ctx.request('/api/v1/presets/claude');
    const badPresetProblem = ctx.expectError(badPresetType, 400, 'bad_request');
    ctx.report('error contract: unknown preset kind → 400 bad_request', !badPresetProblem, badPresetProblem ?? '');

    const badWorldInfoWrite = await ctx.request(`/api/v1/worldinfo/${ctx.encode('__no_such_world__')}`, {
        method: 'PUT',
        body: JSON.stringify({}),
    });
    const badWorldInfoWriteProblem = ctx.expectError(badWorldInfoWrite, 400, 'bad_request');
    ctx.report('PUT /worldinfo/{name} without entries → 400 bad_request', !badWorldInfoWriteProblem, badWorldInfoWriteProblem ?? '');

    const deleteMissingWorldInfo = await ctx.request(`/api/v1/worldinfo/${ctx.encode('__no_such_world__')}`, {
        method: 'DELETE',
    });
    const deleteMissingWorldInfoProblem = ctx.expectError(deleteMissingWorldInfo, 404, 'not_found');
    ctx.report('DELETE /worldinfo/{name} for an unknown book → 404 not_found', !deleteMissingWorldInfoProblem, deleteMissingWorldInfoProblem ?? '');

    const badPresetWrite = await ctx.request(`/api/v1/presets/${ctx.encode('claude')}/${ctx.encode('__no_such_preset__')}`, {
        method: 'PUT',
        body: JSON.stringify({ temperature: 0.7 }),
    });
    const badPresetWriteProblem = ctx.expectError(badPresetWrite, 400, 'bad_request');
    ctx.report('PUT /presets/{type}/{name} with an unknown kind → 400 bad_request', !badPresetWriteProblem, badPresetWriteProblem ?? '');

    const deleteMissingPreset = await ctx.request(`/api/v1/presets/${ctx.encode('chat_completion')}/${ctx.encode('__no_such_preset__')}`, {
        method: 'DELETE',
    });
    const deleteMissingPresetProblem = ctx.expectError(deleteMissingPreset, 404, 'not_found');
    ctx.report('DELETE /presets/{type}/{name} for an unknown preset → 404 not_found', !deleteMissingPresetProblem, deleteMissingPresetProblem ?? '');
}

export async function readStudio(ctx) {
    const worldInfo = await ctx.request('/api/v1/worldinfo');
    const books = Array.isArray(worldInfo.json) ? worldInfo.json : [];
    ctx.report('GET /worldinfo lists books', worldInfo.status === 200 && books.every((b) => typeof b.name === 'string'), `${books.length} books`);
    if (books.length > 0) {
        const book = await ctx.request(`/api/v1/worldinfo/${ctx.encode(books[0].name)}`);
        const entries = Object.keys(book.json?.entries ?? {}).length;
        ctx.report('GET /worldinfo/{name} returns a book', book.status === 200 && book.json?.entries !== undefined, `${entries} entries`);
    }

    for (const kind of ['chat_completion', 'instruct', 'context']) {
        const presets = await ctx.request(`/api/v1/presets/${kind}`);
        const names = Array.isArray(presets.json) ? presets.json : [];
        ctx.report(`GET /presets/${kind} lists names`, presets.status === 200 && names.every((n) => typeof n === 'string'), `${names.length} presets`);
        if (names.length > 0) {
            const preset = await ctx.request(`/api/v1/presets/${kind}/${ctx.encode(names[0])}`);
            ctx.report(
                `GET /presets/${kind}/{name} returns a preset`,
                preset.status === 200 && preset.json?.name === names[0] && preset.json?.data !== undefined,
                Object.keys(preset.json?.data ?? {}).length + ' top-level keys',
            );
        }
    }

    const regex = await ctx.request('/api/v1/regex/apply', {
        method: 'POST',
        body: JSON.stringify({ text: 'Nothing to replace here.', placement: 'ai_output', depth: 0 }),
    });
    ctx.report(
        'POST /regex/apply answers with the text and a per-script report',
        regex.status === 200 && typeof regex.json?.text === 'string' && Array.isArray(regex.json?.runs) && regex.json?.sources !== undefined,
        `${regex.json?.runs?.length ?? '?'} scripts considered`,
    );
    const badRegex = await ctx.request('/api/v1/regex/apply', { method: 'POST', body: JSON.stringify({ text: 'x', placement: 'nowhere' }) });
    const badRegexProblem = ctx.expectError(badRegex, 400, 'bad_request');
    ctx.report('POST /regex/apply with an unknown placement → 400 bad_request', !badRegexProblem, badRegexProblem ?? '');

    const activation = await ctx.request('/api/v1/worldinfo/activate', {
        method: 'POST',
        body: JSON.stringify({ messages: ['A sword and a shield.'], dry_run: true, ...ctx.state.scope }),
    });
    ctx.report(
        'POST /worldinfo/activate answers with buckets and a report',
        activation.status === 200 &&
            Array.isArray(activation.json?.before) &&
            Array.isArray(activation.json?.after) &&
            Array.isArray(activation.json?.activated) &&
            activation.json?.settings?.depth !== undefined &&
            typeof activation.json?.entries_in_scope === 'number',
        `${activation.json?.entries_in_scope ?? '?'} entries in scope, ${activation.json?.activated?.length ?? '?'} activated`,
    );
}

export async function prepareConnections(ctx) {
    const connectionsBefore = await ctx.request('/api/v1/connections');
    ctx.report(
        'GET /connections returns the overview',
        connectionsBefore.status === 200 &&
            Array.isArray(connectionsBefore.json?.profiles) &&
            Array.isArray(connectionsBefore.json?.secrets) &&
            typeof connectionsBefore.json?.active === 'object' &&
            connectionsBefore.json.active !== null,
        `${connectionsBefore.json?.profiles?.length ?? '?'} profiles, ${connectionsBefore.json?.secrets?.length ?? '?'} secrets`,
    );
    ctx.state.previousActiveProfileId = connectionsBefore.json?.active_profile_id ?? null;
    ctx.state.previousSettings = ctx.state.silly ?? null;
}

export async function runWrites(ctx) {
    const { smoke } = ctx;
    const smokeSecretValue = 'sk-smoke-dummy';

    const secretsBefore = await ctx.request('/api/v1/secrets?key=api_key_custom');
    ctx.report(
        'GET /secrets lists masked API keys',
        secretsBefore.status === 200 &&
            secretsBefore.json?.key === 'api_key_custom' &&
            Array.isArray(secretsBefore.json?.items),
        `${secretsBefore.json?.items?.length ?? '?'} items`,
    );

    const createdSecret = await ctx.request('/api/v1/secrets', {
        method: 'POST',
        body: JSON.stringify({ key: 'api_key_custom', value: smokeSecretValue, label: 'Smoke Test' }),
    });
    if (typeof createdSecret.json?.id === 'string') smoke.secretId = createdSecret.json.id;
    const createdSecretEchoesRaw = createdSecret.text.includes(smokeSecretValue);
    const createdSecretRegion = createdSecret.json?.masked_value;
    ctx.report(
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

    const listedSecrets = await ctx.request('/api/v1/secrets');
    const listedSecretItem = Array.isArray(listedSecrets.json?.items)
        ? listedSecrets.json.items.find((item) => item.id === smoke.secretId)
        : null;
    ctx.report(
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
    const createdProfile = await ctx.request('/api/v1/connections/profiles', {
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
    ctx.report(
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
        const updatedProfile = await ctx.request(`/api/v1/connections/profiles/${ctx.encode(smoke.profileId)}`, {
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
        ctx.report(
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

        const activatedProfile = await ctx.request(`/api/v1/connections/profiles/${ctx.encode(smoke.profileId)}/activate`, {
            method: 'POST',
        });
        ctx.report(
            'POST /connections/profiles/{id}/activate switches the active connection',
            activatedProfile.status === 200 &&
                activatedProfile.json?.active_profile_id === smoke.profileId &&
                activatedProfile.json?.active?.format === 'openai_compat' &&
                activatedProfile.json?.active?.url === smokeUrl &&
                activatedProfile.json?.active?.model === 'smoke-model-updated' &&
                activatedProfile.json?.active?.secret_id === smoke.secretId,
            `active ${String(activatedProfile.json?.active_profile_id ?? '?')}`,
        );

        const quickSwitch = await ctx.request('/api/v1/connections/quick-switch', {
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
        ctx.report(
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

        const models = await ctx.request('/api/v1/connections/models', {
            method: 'POST',
            body: JSON.stringify({ profile_id: smoke.profileId, format: 'openai_compat', url: smokeUrl }),
        });
        ctx.report(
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

        const deletedProfile = await ctx.request(`/api/v1/connections/profiles/${ctx.encode(smoke.profileId)}`, {
            method: 'DELETE',
        });
        const deletedProfileId = smoke.profileId;
        if (deletedProfile.status === 200) smoke.profileId = null;
        ctx.report(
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
        ctx.report('PUT /connections/profiles/{id} updates the smoke profile', false, 'profile was not created');
        ctx.report('POST /connections/profiles/{id}/activate switches the active connection', false, 'profile was not created');
        ctx.report('POST /connections/quick-switch updates the active connection', false, 'profile was not created');
        ctx.report('POST /connections/models reports an unreachable endpoint gracefully at HTTP 200', false, 'profile was not created');
        ctx.report('DELETE /connections/profiles/{id} removes the smoke profile', false, 'profile was not created');
    }

    if (smoke.secretId) {
        const deletedSecretId = smoke.secretId;
        const deletedSecret = await ctx.request(`/api/v1/secrets/${ctx.encode('api_key_custom')}/${ctx.encode(deletedSecretId)}`, {
            method: 'DELETE',
        });
        if (deletedSecret.status === 200 && deletedSecret.json?.deleted === true) smoke.secretId = null;
        ctx.report(
            'DELETE /secrets/{key}/{id} removes the smoke secret',
            deletedSecret.status === 200 && deletedSecret.json?.deleted === true,
            deletedSecret.status === 200
                ? `deleted=${String(deletedSecret.json?.deleted)}`
                : `HTTP ${deletedSecret.status} ${deletedSecret.text.slice(0, 120)}`,
        );
        const secretsAfterDelete = await ctx.request('/api/v1/secrets?key=api_key_custom');
        ctx.report(
            'GET /secrets no longer lists the deleted smoke secret',
            secretsAfterDelete.status === 200 &&
                Array.isArray(secretsAfterDelete.json?.items) &&
                !secretsAfterDelete.json.items.some((item) => item.id === deletedSecretId) &&
                !secretsAfterDelete.text.includes(smokeSecretValue),
            `${secretsAfterDelete.json?.items?.length ?? '?'} items left`,
        );
    } else {
        ctx.report('DELETE /secrets/{key}/{id} removes the smoke secret', false, 'secret was not created');
    }

    const extensionsBefore = await ctx.request('/api/v1/extensions');
    ctx.report(
        'GET /extensions lists Pi extensions',
        extensionsBefore.status === 200 &&
            Array.isArray(extensionsBefore.json?.extensions) &&
            extensionsBefore.json.extensions.some((extension) => typeof extension.id === 'string' && typeof extension.builtin === 'boolean'),
        `${extensionsBefore.json?.extensions?.length ?? '?'} extensions`,
    );

    const createdExtension = await ctx.request('/api/v1/extensions', {
        method: 'POST',
        body: JSON.stringify({
            name: 'Smoke Extension',
            description: 'temporary smoke test extension',
            code: 'export default function (pi) {}\n',
        }),
    });
    if (typeof createdExtension.json?.id === 'string') smoke.extensionId = createdExtension.json.id;
    ctx.report(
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
        const fetchedExtension = await ctx.request(`/api/v1/extensions/${ctx.encode(smoke.extensionId)}`);
        ctx.report(
            'GET /extensions/{id} returns the extension with its code',
            fetchedExtension.status === 200 &&
                fetchedExtension.json?.id === smoke.extensionId &&
                fetchedExtension.json?.code === 'export default function (pi) {}\n',
            fetchedExtension.status === 200 ? `id ${smoke.extensionId}` : `HTTP ${fetchedExtension.status}`,
        );

        const toggledExtension = await ctx.request(`/api/v1/extensions/${ctx.encode(smoke.extensionId)}/toggle`, {
            method: 'PATCH',
            body: JSON.stringify({ enabled: false }),
        });
        ctx.report(
            'PATCH /extensions/{id}/toggle disables the extension',
            toggledExtension.status === 200 &&
                toggledExtension.json?.id === smoke.extensionId &&
                toggledExtension.json?.enabled === false,
            toggledExtension.status === 200
                ? `enabled=${String(toggledExtension.json?.enabled)}`
                : `HTTP ${toggledExtension.status} ${toggledExtension.text.slice(0, 120)}`,
        );

        const updatedExtension = await ctx.request(`/api/v1/extensions/${ctx.encode(smoke.extensionId)}`, {
            method: 'PUT',
            body: JSON.stringify({
                name: 'Smoke Extension Updated',
                description: 'temporary smoke test extension',
                code: 'export default function (pi) {}\n',
            }),
        });
        ctx.report(
            'PUT /extensions/{id} updates the extension',
            updatedExtension.status === 200 &&
                updatedExtension.json?.id === smoke.extensionId &&
                updatedExtension.json?.name === 'Smoke Extension Updated' &&
                updatedExtension.json?.enabled === false,
            `name ${String(updatedExtension.json?.name ?? '?')}`,
        );

        const deletedExtension = await ctx.request(`/api/v1/extensions/${ctx.encode(smoke.extensionId)}`, {
            method: 'DELETE',
        });
        if (deletedExtension.status === 200 && deletedExtension.json?.deleted === true) smoke.extensionId = null;
        ctx.report(
            'DELETE /extensions/{id} removes the temporary extension',
            deletedExtension.status === 200 && deletedExtension.json?.deleted === true,
            `deleted=${String(deletedExtension.json?.deleted)}`,
        );
    } else {
        ctx.report('GET /extensions/{id} returns the extension with its code', false, 'extension was not created');
        ctx.report('PATCH /extensions/{id}/toggle disables the extension', false, 'extension was not created');
        ctx.report('PUT /extensions/{id} updates the extension', false, 'extension was not created');
        ctx.report('DELETE /extensions/{id} removes the temporary extension', false, 'extension was not created');
    }
}
