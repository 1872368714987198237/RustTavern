import fs from 'node:fs';
import path from 'node:path';

export async function writeRenderSnapshot(ctx) {
    if (!ctx.args.snapshot || !ctx.state.renderHtml) return;
    const greeting = ctx.state.greeting;
    const greetingRender = greeting
        ? await ctx.request('/api/v1/render', { method: 'POST', body: JSON.stringify({ text: greeting, placement: 'ai_output', is_first: true }) })
        : null;
    fs.mkdirSync(ctx.args.snapshot, { recursive: true });
    const target = path.join(ctx.args.snapshot, 'render-snapshot.html');
    fs.writeFileSync(
        target,
        '<!doctype html><meta charset="utf-8"><title>render snapshot</title><body style="background:#141414;color:#eee;font:16px/1.6 sans-serif;max-width:720px;margin:24px auto">' +
            `<h3>sample</h3><div class="mes_text">${ctx.state.renderHtml}</div>` +
            (greetingRender?.json?.html ? `<h3>greeting</h3><div class="mes_text">${greetingRender.json.html}</div>` : ''),
    );
    console.log(`snapshot written to ${target}`);
}

export async function readPromptAndGeneration(ctx) {
    const scope = ctx.state.scope;
    const assembled = await ctx.request('/api/v1/prompt/assemble', {
        method: 'POST',
        body: JSON.stringify({ messages: [{ role: 'user', content: 'Hello there.' }], max_context: 8000, ...scope }),
    });
    ctx.report(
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
    ctx.report(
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
    ctx.report(
        'POST /prompt/assemble returns the inspector fields and wire payload preview',
        assembled.status === 200 &&
            arrayFieldsPresent &&
            presetEntriesShaped &&
            wirePreview !== null &&
            typeof wirePreview === 'object',
        `${presetEntries.length} preset entries, ${assembled.json?.world_info_entries?.length ?? '?'} world entries, wire ${wirePreview ? 'object' : 'missing'}`,
    );

    const abortUnknown = await ctx.request('/api/v1/generation/abort', {
        method: 'POST',
        body: JSON.stringify({ generation_id: '__no_such_generation__' }),
    });
    ctx.report(
        'POST /generation/abort for an unknown id answers { aborted: false }',
        abortUnknown.status === 200 && abortUnknown.json?.aborted === false,
        JSON.stringify(abortUnknown.json ?? abortUnknown.text.slice(0, 80)),
    );

    const missingGeneration = await ctx.request(`/api/v1/generation/${ctx.encode('__no_such_generation__')}`);
    const missingGenerationProblem = ctx.expectError(missingGeneration, 404, 'not_found');
    ctx.report('GET /generation/{id} for an unknown id → 404 not_found', !missingGenerationProblem, missingGenerationProblem ?? '');

    const badGenerationOperation = await ctx.request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({ character: 'Alice', operation: 'not-an-operation' }),
    });
    const badGenerationOperationProblem = ctx.expectError(badGenerationOperation, 400, 'bad_request');
    ctx.report(
        'POST /generation/start with an unknown operation → 400 bad_request',
        !badGenerationOperationProblem,
        badGenerationOperationProblem ?? '',
    );

    const missingCharacterGeneration = await ctx.request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({ operation: 'normal' }),
    });
    const missingCharacterGenerationProblem = ctx.expectError(missingCharacterGeneration, 400, 'bad_request');
    ctx.report(
        'POST /generation/start without character → 400 bad_request',
        !missingCharacterGenerationProblem,
        missingCharacterGenerationProblem ?? '',
    );

    const missingChatGeneration = await ctx.request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({ character: 'Alice', operation: 'normal' }),
    });
    const missingChatGenerationProblem = ctx.expectError(missingChatGeneration, 400, 'bad_request');
    ctx.report(
        'POST /generation/start for a persisting operation without chat → 400 bad_request',
        !missingChatGenerationProblem,
        missingChatGenerationProblem ?? '',
    );

    const badImageAttachment = await ctx.request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({
            character: '__no_such_character__',
            chat: '__no_such_chat__.jsonl',
            operation: 'normal',
            attachments: [{ id: 'img-1', kind: 'image', name: 'screen.png', mime_type: 'image/png' }],
        }),
    });
    const badImageAttachmentProblem = ctx.expectError(badImageAttachment, 400, 'bad_request');
    ctx.report(
        'POST /generation/start rejects an image attachment without data_url → 400 bad_request',
        !badImageAttachmentProblem,
        badImageAttachmentProblem ?? '',
    );

    const attachmentWrongOperation = await ctx.request('/api/v1/generation/start', {
        method: 'POST',
        body: JSON.stringify({
            character: '__no_such_character__',
            chat: '__no_such_chat__.jsonl',
            operation: 'continue',
            attachments: [{ id: 'txt-1', kind: 'text', name: 'notes.md', mime_type: 'text/markdown', text_content: 'smoke notes' }],
        }),
    });
    const attachmentWrongOperationProblem = ctx.expectError(attachmentWrongOperation, 400, 'bad_request');
    ctx.report(
        'POST /generation/start rejects attachments outside normal generation → 400 bad_request',
        !attachmentWrongOperationProblem,
        attachmentWrongOperationProblem ?? '',
    );

    const branchMissingChat = await ctx.request('/api/v1/generation/branch', {
        method: 'POST',
        body: JSON.stringify({ character: '__no_such_character__', chat: '__no_such_chat__.jsonl' }),
    });
    const branchMissingChatProblem = ctx.expectError(branchMissingChat, 404, 'not_found');
    ctx.report(
        'POST /generation/branch for an unknown chat → 404 not_found',
        !branchMissingChatProblem,
        branchMissingChatProblem ?? '',
    );
}

export async function runToolsAndAssistantInteractive(ctx) {
    const { smoke } = ctx;
    const diceRoll = await ctx.request('/api/v1/dice/roll', {
        method: 'POST',
        body: JSON.stringify({ formula: '2d20kh1+5', label: 'Smoke Check', dc: 15 }),
    });
    ctx.report(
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

    const toolsList = await ctx.request('/api/v1/tools');
    const toolNames = Array.isArray(toolsList.json?.tools) ? toolsList.json.tools.map((tool) => tool.name) : [];
    ctx.report(
        'GET /tools lists the built-in Pi micro-tools',
        toolsList.status === 200 &&
            toolNames.includes('roll_dice') &&
            toolNames.includes('update_state') &&
            toolNames.includes('recall_chat') &&
            toolNames.includes('calc'),
        `${toolNames.length} tools`,
    );

    const toolResultUnknown = await ctx.request(
        `/api/v1/generation/${ctx.encode('__no_such_generation__')}/tool-result`,
        {
            method: 'POST',
            body: JSON.stringify({ call_id: 'call_1', ok: true, content: 'ok' }),
        },
    );
    const toolResultUnknownProblem = ctx.expectError(toolResultUnknown, 404, 'not_found');
    ctx.report(
        'POST /generation/{id}/tool-result for an unknown id → 404 not_found',
        !toolResultUnknownProblem,
        toolResultUnknownProblem ?? '',
    );

    const assistantCardBefore = await ctx.request(`/api/v1/characters/${ctx.encode('__assistant__.png')}`);
    const assistantExisted = assistantCardBefore.status === 200;
    const ensuredAssistant = await ctx.request('/api/v1/assistant/ensure', {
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
    ctx.report(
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
        const patchedTopic = await ctx.request('/api/v1/assistant/topic', {
            method: 'PATCH',
            body: JSON.stringify({
                character: smoke.assistantName,
                chat: smoke.assistantChat,
                title: 'Smoke Topic Renamed',
            }),
        });
        ctx.report(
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

        const stateQuery = `character=${ctx.encode(smoke.assistantName)}&chat=${ctx.encode(smoke.assistantChat)}`;
        const initialState = await ctx.request(`/api/v1/interactive/state?${stateQuery}`);
        ctx.report(
            'GET /interactive/state returns the initial interactive state',
            initialState.status === 200 &&
                typeof initialState.json?.version === 'number' &&
                typeof initialState.json?.state === 'object' &&
                initialState.json?.reaction_mode === 'queue',
            `v${String(initialState.json?.version ?? '?')}`,
        );

        const patchedState = await ctx.request('/api/v1/interactive/state', {
            method: 'PATCH',
            body: JSON.stringify({
                character: smoke.assistantName,
                chat: smoke.assistantChat,
                patch: { hp: 12, location: '黑森林' },
                reason: 'smoke init',
                source: 'smoke',
            }),
        });
        ctx.report(
            'PATCH /interactive/state applies a merge patch and bumps the version',
            patchedState.status === 200 &&
                typeof patchedState.json?.version === 'number' &&
                patchedState.json.version >= 1 &&
                patchedState.json?.state?.hp === 12 &&
                patchedState.json?.state?.location === '黑森林',
            `v${String(patchedState.json?.version ?? '?')}`,
        );

        const widgetCards = await ctx.request(`/api/v1/interactive/cards?${stateQuery}`);
        const cards = Array.isArray(widgetCards.json?.cards) ? widgetCards.json.cards : [];
        ctx.report(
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

        const diceEvent = await ctx.request('/api/v1/dice/roll', {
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
        ctx.report(
            'POST /dice/roll with record_event appends a widget event',
            diceEvent.status === 200 &&
                typeof diceEvent.json?.widget_event?.id === 'string' &&
                diceEvent.json.widget_event.source === 'dice' &&
                diceEvent.json.widget_event.event === 'dice_rolled' &&
                diceEvent.json.widget_event.consumed === false,
            `event ${String(diceEvent.json?.widget_event?.id ?? '?')}`,
        );

        const recordedEvent = await ctx.request('/api/v1/interactive/events', {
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
        ctx.report(
            'POST /interactive/events records a widget event and applies its patch',
            recordedEvent.status === 200 &&
                typeof recordedEventId === 'string' &&
                recordedEvent.json?.effective_reaction === 'queue' &&
                recordedEvent.json?.state?.state?.clicks === 1,
            `event ${String(recordedEventId ?? '?')}`,
        );

        const pendingEvents = await ctx.request(`/api/v1/interactive/events?${stateQuery}&pending_only=true`);
        ctx.report(
            'GET /interactive/events lists pending widget events',
            pendingEvents.status === 200 &&
                pendingEvents.json?.reaction_mode === 'queue' &&
                Array.isArray(pendingEvents.json?.events) &&
                pendingEvents.json.events.some((event) => event.id === recordedEventId) &&
                pendingEvents.json.events.every((event) => event.consumed === false),
            `${pendingEvents.json?.events?.length ?? '?'} pending`,
        );

        const consumedEvents = await ctx.request('/api/v1/interactive/events/consume', {
            method: 'POST',
            body: JSON.stringify({
                character: smoke.assistantName,
                chat: smoke.assistantChat,
                event_ids: recordedEventId ? [recordedEventId] : [],
            }),
        });
        ctx.report(
            'POST /interactive/events/consume marks matching events consumed',
            consumedEvents.status === 200 &&
                Array.isArray(consumedEvents.json?.consumed) &&
                consumedEvents.json.consumed.some((event) => event.id === recordedEventId) &&
                typeof consumedEvents.json?.remaining_pending === 'number',
            `remaining ${String(consumedEvents.json?.remaining_pending ?? '?')}`,
        );

        const rolledBackState = await ctx.request('/api/v1/interactive/state/rollback', {
            method: 'POST',
            body: JSON.stringify({
                character: smoke.assistantName,
                chat: smoke.assistantChat,
                target_version: 1,
            }),
        });
        ctx.report(
            'POST /interactive/state/rollback restores a prior snapshot',
            rolledBackState.status === 200 &&
                rolledBackState.json?.version === 1 &&
                rolledBackState.json?.state?.hp === 12 &&
                rolledBackState.json?.state?.clicks === undefined,
            `v${String(rolledBackState.json?.version ?? '?')}`,
        );

        const recallSearch = await ctx.request('/api/v1/interactive/recall', {
            method: 'POST',
            body: JSON.stringify({
                character: smoke.assistantName,
                chat: smoke.assistantChat,
                query: 'smoke topic',
                limit: 3,
            }),
        });
        ctx.report(
            'POST /interactive/recall searches chat history',
            recallSearch.status === 200 && Array.isArray(recallSearch.json?.hits),
            `${recallSearch.json?.hits?.length ?? '?'} hits`,
        );
    } else {
        ctx.report('PATCH /assistant/topic updates the topic title and keeps the prompt', false, 'ensure did not return a chat');
        ctx.report('GET /interactive/state returns the initial interactive state', false, 'ensure did not return a chat');
        ctx.report('PATCH /interactive/state applies a merge patch and bumps the version', false, 'ensure did not return a chat');
        ctx.report('GET /interactive/cards maps the live state into native cards', false, 'ensure did not return a chat');
        ctx.report('POST /dice/roll with record_event appends a widget event', false, 'ensure did not return a chat');
        ctx.report('POST /interactive/events records a widget event and applies its patch', false, 'ensure did not return a chat');
        ctx.report('GET /interactive/events lists pending widget events', false, 'ensure did not return a chat');
        ctx.report('POST /interactive/events/consume marks matching events consumed', false, 'ensure did not return a chat');
        ctx.report('POST /interactive/state/rollback restores a prior snapshot', false, 'ensure did not return a chat');
        ctx.report('POST /interactive/recall searches chat history', false, 'ensure did not return a chat');
    }
}

export async function runCompare(ctx) {
    const { smoke } = ctx;
    if (!smoke.cardChat) {
        if (!smoke.cardName) {
            ctx.report('POST /generation/compare with one profile → 400 bad_request', false, 'card was not created');
            ctx.report('POST /generation/compare with an unknown profile → 404 not_found', false, 'card was not created');
            ctx.report('POST /generation/compare starts one quiet stream per profile', false, 'card was not created');
        }
        return;
    }

    const compareProfiles = [];
    for (const [suffix, model] of [['A', 'smoke-compare-a'], ['B', 'smoke-compare-b']]) {
        const createdCompareProfile = await ctx.request('/api/v1/connections/profiles', {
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
    const compareTooFew = await ctx.request('/api/v1/generation/compare', {
        method: 'POST',
        body: JSON.stringify({
            character: smoke.cardName,
            chat: smoke.cardChat,
            profile_ids: compareProfiles.slice(0, 1).map((profile) => profile.id),
        }),
    });
    const compareTooFewProblem = ctx.expectError(compareTooFew, 400, 'bad_request');
    ctx.report('POST /generation/compare with one profile → 400 bad_request', !compareTooFewProblem, compareTooFewProblem ?? '');
    if (compareProfiles.length === 2) {
        const compareMissing = await ctx.request('/api/v1/generation/compare', {
            method: 'POST',
            body: JSON.stringify({
                character: smoke.cardName,
                chat: smoke.cardChat,
                profile_ids: [compareProfiles[0].id, '__no_such_profile__'],
            }),
        });
        const compareMissingProblem = ctx.expectError(compareMissing, 404, 'not_found');
        ctx.report('POST /generation/compare with an unknown profile → 404 not_found', !compareMissingProblem, compareMissingProblem ?? '');
        const compared = await ctx.request('/api/v1/generation/compare', {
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
        ctx.report(
            'POST /generation/compare starts one quiet stream per profile',
            compared.status === 200 &&
                items.length === 2 &&
                new Set(items.map((item) => item.generation_id)).size === 2 &&
                items[0]?.profile_id !== items[1]?.profile_id &&
                items.every((item) => typeof item.stream_id === 'string' && item.stream_id === item.generation_id && typeof item.model === 'string' && item.model.startsWith('smoke-compare-')),
            `${items.length} items`,
        );
        for (const generationId of smoke.compareGenerations) {
            await ctx.request('/api/v1/generation/abort', { method: 'POST', body: JSON.stringify({ generation_id: generationId }) });
        }
        smoke.compareGenerations = [];
    } else {
        ctx.report('POST /generation/compare with an unknown profile → 404 not_found', false, 'compare profiles were not created');
        ctx.report('POST /generation/compare starts one quiet stream per profile', false, 'compare profiles were not created');
    }
    for (const profile of compareProfiles) {
        const deletedCompareProfile = await ctx.request(`/api/v1/connections/profiles/${ctx.encode(profile.id)}`, { method: 'DELETE' });
        if (deletedCompareProfile.status === 200) {
            smoke.compareProfileIds = smoke.compareProfileIds.filter((id) => id !== profile.id);
        }
    }
}

export async function runCherryImport(ctx) {
    const { smoke } = ctx;
    if (!smoke.cardChat) {
        if (smoke.cardName) {
            for (const failedName of [
                'POST /import/cherry-studio dry_run previews without writing',
                'POST /import/cherry-studio writes the imported topic as a chat',
                'Cherry Studio import persisted the imported messages',
            ]) {
                ctx.report(failedName, false, 'chat was not created');
            }
        }
        return;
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
    const cherryDry = await ctx.request('/api/v1/import/cherry-studio', {
        method: 'POST',
        body: JSON.stringify({ data: cherryExport, dry_run: true, target_character: smoke.cardName }),
    });
    const dryItem = cherryDry.json?.items?.[0];
    ctx.report(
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
    const cherryReal = await ctx.request('/api/v1/import/cherry-studio', {
        method: 'POST',
        body: JSON.stringify({ data: cherryExport, dry_run: false, target_character: smoke.cardName }),
    });
    const realItem = cherryReal.json?.items?.[0];
    const cherryChatFile = typeof realItem?.chat_file === 'string' ? realItem.chat_file : null;
    ctx.report(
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
        const cherryRepeat = await ctx.request('/api/v1/import/cherry-studio', {
            method: 'POST',
            body: JSON.stringify({ data: cherryExport, dry_run: false, target_character: smoke.cardName }),
        });
        const repeatItem = cherryRepeat.json?.items?.[0];
        ctx.report(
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
        const importedChat = await ctx.request(
            `/api/v1/chats/${ctx.encode(smoke.cardName)}/${ctx.encode(cherryChatFile)}`,
        );
        ctx.report(
            'Cherry Studio import persisted the imported messages',
            importedChat.status === 200 &&
                Array.isArray(importedChat.json?.messages) &&
                importedChat.json.messages.length === 2 &&
                importedChat.json.messages[0]?.mes === 'Hello Cherry' &&
                importedChat.json.messages[1]?.mes === 'Hi from Cherry',
            `${importedChat.json?.messages?.length ?? '?'} messages`,
        );
        await ctx.request(`/api/v1/chats/${ctx.encode(smoke.cardName)}/${ctx.encode(cherryChatFile)}`, {
            method: 'DELETE',
        });
    } else {
        ctx.report('POST /import/cherry-studio re-import skips existing topics by default', false, 'import did not return a chat_file');
        ctx.report('Cherry Studio import persisted the imported messages', false, 'import did not return a chat_file');
    }
}

async function eventsFeedAnswers(ctx) {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 5000);
    try {
        const response = await fetch(`${ctx.base}/api/v1/events`, {
            headers: { accept: 'text/event-stream', ...(ctx.auth ? { authorization: ctx.auth } : {}), ...ctx.csrfHeaders() },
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

export async function checkEvents(ctx) {
    const events = await eventsFeedAnswers(ctx);
    ctx.report('GET /events answers as an event stream', events.ok, events.detail);
}
