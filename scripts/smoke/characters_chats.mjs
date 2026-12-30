export async function checkErrorContracts(ctx) {
    const missingCharacter = await ctx.request('/api/v1/characters/__no_such_character__');
    ctx.report(
        'error contract: unknown character → 404 not_found',
        !ctx.expectError(missingCharacter, 404, 'not_found'),
        ctx.expectError(missingCharacter, 404, 'not_found') ?? missingCharacter.json.error.message,
    );

    const badImport = await ctx.request('/api/v1/characters/import', {
        method: 'POST',
        body: JSON.stringify({ format: 'yaml' }),
    });
    const badImportProblem = ctx.expectError(badImport, 400, 'bad_request');
    ctx.report('POST /characters/import rejects an unknown format → 400 bad_request', !badImportProblem, badImportProblem ?? '');

    const updateMissingCharacter = await ctx.request(`/api/v1/characters/${ctx.encode('__no_such_character__')}`, {
        method: 'PUT',
        body: JSON.stringify({ description: 'probe' }),
    });
    const updateMissingProblem = ctx.expectError(updateMissingCharacter, 404, 'not_found');
    ctx.report('PUT /characters/{name} for an unknown card → 404 not_found', !updateMissingProblem, updateMissingProblem ?? '');

    const deleteMissingCharacter = await ctx.request(`/api/v1/characters/${ctx.encode('__no_such_character__')}?delete_chats=false`, {
        method: 'DELETE',
    });
    const deleteMissingCharacterProblem = ctx.expectError(deleteMissingCharacter, 404, 'not_found');
    ctx.report('DELETE /characters/{name} for an unknown card → 404 not_found', !deleteMissingCharacterProblem, deleteMissingCharacterProblem ?? '');

    const createMissingChat = await ctx.request(`/api/v1/chats/${ctx.encode('__no_such_character__')}`, {
        method: 'POST',
        body: '{}',
    });
    const createMissingChatProblem = ctx.expectError(createMissingChat, 404, 'not_found');
    ctx.report('POST /chats/{character} for an unknown character → 404 not_found', !createMissingChatProblem, createMissingChatProblem ?? '');

    const badSaveChat = await ctx.request(`/api/v1/chats/${ctx.encode('__no_such_character__')}/${ctx.encode('__no_such_chat__.jsonl')}`, {
        method: 'PUT',
        body: JSON.stringify({ messages: 'not-an-array' }),
    });
    const badSaveChatProblem = ctx.expectError(badSaveChat, 400, 'bad_request');
    ctx.report('PUT /chats/{character}/{file} with an invalid body → 400 bad_request', !badSaveChatProblem, badSaveChatProblem ?? '');

    const deleteMissingChat = await ctx.request(`/api/v1/chats/${ctx.encode('__no_such_character__')}/${ctx.encode('__no_such_chat__.jsonl')}`, {
        method: 'DELETE',
    });
    const deleteMissingChatProblem = ctx.expectError(deleteMissingChat, 404, 'not_found');
    ctx.report('DELETE /chats/{character}/{file} for an unknown chat → 404 not_found', !deleteMissingChatProblem, deleteMissingChatProblem ?? '');

    const checkpointMissingChat = await ctx.request('/api/v1/chats/checkpoint', {
        method: 'POST',
        body: JSON.stringify({
            character: '__no_such_character__',
            chat_file: '__no_such_chat__.jsonl',
            keep_until_index: 0,
        }),
    });
    const checkpointMissingChatProblem = ctx.expectError(checkpointMissingChat, 404, 'not_found');
    ctx.report(
        'POST /chats/checkpoint for an unknown chat → 404 not_found',
        !checkpointMissingChatProblem,
        checkpointMissingChatProblem ?? '',
    );
}

export async function readCharactersAndChats(ctx) {
    const characters = await ctx.request('/api/v1/characters');
    const characterList = Array.isArray(characters.json) ? characters.json : [];
    ctx.state.characterList = characterList;
    ctx.report(
        'GET /characters lists cards',
        characters.status === 200 && characterList.every((card) => typeof card.name === 'string' && card.shallow === true),
        `${characterList.length} cards`,
    );

    let firstChat = null;
    let greeting = null;
    if (characterList.length > 0) {
        const name = characterList[0].name;
        const card = await ctx.request(`/api/v1/characters/${ctx.encode(name)}`);
        ctx.report(
            `GET /characters/{name} returns a whole card`,
            card.status === 200 && card.json?.name === name && typeof card.json?.first_mes === 'string',
            `${card.json?.description?.length ?? 0} chars of description`,
        );

        const chats = await ctx.request(`/api/v1/characters/${ctx.encode(name)}/chats`);
        const chatList = Array.isArray(chats.json) ? chats.json : [];
        ctx.report(
            'GET /characters/{name}/chats lists chats',
            chats.status === 200 && chatList.every((chat) => typeof chat.file_name === 'string'),
            `${chatList.length} chats`,
        );
        firstChat = chatList[0] ?? null;
    }

    const chats = await ctx.request('/api/v1/chats');
    const chatList = Array.isArray(chats.json) ? chats.json : [];
    ctx.report('GET /chats lists every chat', chats.status === 200, `${chatList.length} chats`);
    firstChat ??= chatList[0] ?? null;

    if (firstChat) {
        const path = `/api/v1/chats/${ctx.encode(firstChat.character_name)}/${ctx.encode(firstChat.file_name)}`;
        const chat = await ctx.request(path);
        ctx.report(
            'GET /chats/{character}/{file} returns messages',
            chat.status === 200 && Array.isArray(chat.json?.messages) && chat.json.messages.every((m) => typeof m.mes === 'string'),
            `${chat.json?.messages?.length ?? 0} messages`,
        );
        const chatEtag = chat.headers.get('etag');
        ctx.report(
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
            const tailed = await ctx.request(`${path}?tail=1`);
            const tailedMessages = Array.isArray(tailed.json?.messages) ? tailed.json.messages : [];
            ctx.report(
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
            ctx.report(
                'GET /chats/{character}/{file}?tail=1 returns the last window with the full-chat hash',
                false,
                'chat has no messages',
            );
        }
        if (chat.status === 200 && typeof chat.json?.chat_hash === 'string') {
            const staleSave = await ctx.request(path, {
                method: 'PUT',
                body: JSON.stringify({
                    base_hash: '00000000000000000000000000000000',
                    messages: [{ name: 'Smoke', is_user: true, mes: 'stale base hash probe' }],
                }),
            });
            const staleDetails = staleSave.json?.error?.details;
            ctx.report(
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
            const staleIfMatch = await ctx.request(path, {
                method: 'PUT',
                headers: { 'if-match': '"stale-hash"' },
                body: JSON.stringify({ messages: [{ name: 'Smoke', is_user: true, mes: 'stale if-match probe' }] }),
            });
            ctx.report(
                'PUT /chats/{character}/{file} with a stale If-Match → 409 conflict',
                staleIfMatch.status === 409 && staleIfMatch.json?.error?.code === 'conflict',
                staleIfMatch.status === 409 ? 'conflict' : `HTTP ${staleIfMatch.status}`,
            );
        }
        greeting = chat.json?.messages?.find((message) => !message.is_system && !message.is_user)?.mes ?? chat.json?.messages?.[0]?.mes ?? null;
    }

    ctx.state.firstChat = firstChat;
    ctx.state.greeting = greeting;
    ctx.state.scope = firstChat
        ? { character: firstChat.character_name, chat: firstChat.file_name }
        : characterList.length > 0
          ? { character: characterList[0].name }
          : {};

    const personas = await ctx.request('/api/v1/personas');
    const personaList = Array.isArray(personas.json) ? personas.json : [];
    ctx.report(
        'GET /personas lists the user identities',
        personas.status === 200 && personaList.every((p) => typeof p.avatar === 'string' && typeof p.name === 'string'),
        `${personaList.length} personas`,
    );

    const groups = await ctx.request('/api/v1/groups');
    const groupList = Array.isArray(groups.json) ? groups.json : [];
    ctx.report('GET /groups lists group chats', groups.status === 200 && groupList.every((g) => typeof g.id === 'string'), `${groupList.length} groups`);
    if (groupList.length > 0) {
        const group = await ctx.request(`/api/v1/groups/${ctx.encode(groupList[0].id)}`);
        ctx.report('GET /groups/{id} returns a group', group.status === 200 && group.json?.id === groupList[0].id);
    }
}

export async function runGroups(ctx) {
    const { smoke } = ctx;
    const createdGroup = await ctx.request('/api/v1/groups', {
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
    ctx.report(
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
        const updatedGroup = await ctx.request(`/api/v1/groups/${ctx.encode(smoke.groupId)}`, {
            method: 'PUT',
            body: JSON.stringify({ name: 'Smoke Group Updated', fav: true, members: ['a.png'] }),
        });
        ctx.report(
            'PUT /groups/{id} updates the temporary group',
            updatedGroup.status === 200 &&
                updatedGroup.json?.id === smoke.groupId &&
                updatedGroup.json?.name === 'Smoke Group Updated' &&
                updatedGroup.json?.fav === true &&
                Array.isArray(updatedGroup.json?.members) &&
                updatedGroup.json.members.includes('a.png'),
            `name ${String(updatedGroup.json?.name ?? '?')}`,
        );
        const deletedGroup = await ctx.request(`/api/v1/groups/${ctx.encode(smoke.groupId)}`, { method: 'DELETE' });
        const deletedGroupId = smoke.groupId;
        if (deletedGroup.status === 200 && deletedGroup.json?.deleted === true) smoke.groupId = null;
        ctx.report(
            'DELETE /groups/{id} removes the temporary group',
            deletedGroup.status === 200 &&
                deletedGroup.json?.deleted === true &&
                (await ctx.request(`/api/v1/groups/${ctx.encode(deletedGroupId)}`)).status === 404,
            `deleted=${String(deletedGroup.json?.deleted)}`,
        );
    } else {
        ctx.report('PUT /groups/{id} updates the temporary group', false, 'group was not created');
        ctx.report('DELETE /groups/{id} removes the temporary group', false, 'group was not created');
    }
}

export async function runQuickReplies(ctx) {
    const { smoke } = ctx;
    const quickReplyName = 'Smoke Quick Replies';
    const savedQuickReply = await ctx.request(`/api/v1/quick-replies/${ctx.encode(quickReplyName)}`, {
        method: 'PUT',
        body: JSON.stringify({
            qr_list: [{ id: 0, label: 'Hello', title: 'Greet', message: 'Hello from smoke', icon: '👋' }],
            disableSend: true,
        }),
    });
    if (savedQuickReply.status === 200) smoke.quickReplyName = quickReplyName;
    ctx.report(
        'PUT /quick-replies/{name} saves a quick reply set',
        savedQuickReply.status === 200 &&
            savedQuickReply.json?.name === quickReplyName &&
            Array.isArray(savedQuickReply.json?.qr_list) &&
            savedQuickReply.json.qr_list[0]?.label === 'Hello' &&
            savedQuickReply.json.qr_list[0]?.message === 'Hello from smoke',
        savedQuickReply.status === 200 ? `items ${savedQuickReply.json?.qr_list?.length ?? '?'}` : `HTTP ${savedQuickReply.status}`,
    );
    const listedQuickReplies = await ctx.request('/api/v1/quick-replies');
    ctx.report(
        'GET /quick-replies lists the saved set',
        listedQuickReplies.status === 200 &&
            Array.isArray(listedQuickReplies.json?.sets) &&
            listedQuickReplies.json.sets.some((set) => set.name === quickReplyName && set.qr_list?.[0]?.label === 'Hello'),
        `${listedQuickReplies.json?.sets?.length ?? '?'} sets`,
    );
    if (smoke.quickReplyName) {
        const deletedQuickReply = await ctx.request(`/api/v1/quick-replies/${ctx.encode(smoke.quickReplyName)}`, { method: 'DELETE' });
        if (deletedQuickReply.status === 200 && deletedQuickReply.json?.deleted === true) smoke.quickReplyName = null;
        ctx.report(
            'DELETE /quick-replies/{name} removes the temporary set',
            deletedQuickReply.status === 200 && deletedQuickReply.json?.deleted === true,
            `deleted=${String(deletedQuickReply.json?.deleted)}`,
        );
    } else {
        ctx.report('DELETE /quick-replies/{name} removes the temporary set', false, 'quick reply set was not saved');
    }
}

export async function runCardCreate(ctx) {
    const { smoke } = ctx;
    const cardName = `SmokeWaveC-${Date.now()}`;
    const createdCard = await ctx.request('/api/v1/characters', {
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
    ctx.report(
        'POST /characters creates a temporary character card',
        createdCard.status === 200 &&
            createdCard.json?.name === cardName &&
            createdCard.json?.description === 'Temporary Wave C card' &&
            createdCard.json?.first_mes === 'Hello from a searchable smoke greeting.' &&
            Array.isArray(createdCard.json?.alternate_greetings) &&
            createdCard.json.alternate_greetings.includes('Alternate smoke greeting.'),
        createdCard.status === 200 ? `avatar ${String(createdCard.json?.avatar ?? '?')}` : `HTTP ${createdCard.status}`,
    );
}

export async function runCardExportsAndChat(ctx) {
    const { smoke } = ctx;
    if (!smoke.cardName) {
        ctx.report('GET /characters/{name}/export returns the JSON card as an attachment', false, 'card was not created');
        ctx.report('GET /characters/{name}/export?format=png returns a PNG attachment', false, 'card was not created');
        ctx.report('POST /chats/{character} creates a chat for the temporary card', false, 'card was not created');
        return;
    }

    const exportJson = await ctx.request(`/api/v1/characters/${ctx.encode(smoke.cardName)}/export`);
    const exportJsonType = exportJson.headers.get('content-type') ?? '';
    const exportJsonDisposition = exportJson.headers.get('content-disposition') ?? '';
    ctx.report(
        'GET /characters/{name}/export returns the JSON card as an attachment',
        exportJson.status === 200 &&
            exportJsonType.startsWith('application/json') &&
            exportJsonDisposition.includes('attachment') &&
            exportJsonDisposition.includes('.json') &&
            exportJson.json !== null,
        `${exportJsonType}, ${exportJsonDisposition.slice(0, 48)}`,
    );
    const exportPng = await ctx.request(`/api/v1/characters/${ctx.encode(smoke.cardName)}/export?format=png`);
    const exportPngType = exportPng.headers.get('content-type') ?? '';
    const exportPngDisposition = exportPng.headers.get('content-disposition') ?? '';
    ctx.report(
        'GET /characters/{name}/export?format=png returns a PNG attachment',
        exportPng.status === 200 &&
            exportPngType.startsWith('image/png') &&
            exportPngDisposition.includes('attachment') &&
            exportPngDisposition.includes('.png'),
        `${exportPngType}, ${exportPngDisposition.slice(0, 48)}`,
    );

    const createdChat = await ctx.request(`/api/v1/chats/${ctx.encode(smoke.cardName)}`, {
        method: 'POST',
        body: JSON.stringify({ file_name: 'smoke-search.jsonl', greeting: 'Hello from a searchable smoke greeting.' }),
    });
    if (createdChat.status === 200 && typeof createdChat.json?.file_name === 'string') {
        smoke.cardChat = createdChat.json.file_name;
    }
    ctx.report(
        'POST /chats/{character} creates a chat for the temporary card',
        createdChat.status === 200 && typeof smoke.cardChat === 'string',
        `chat ${String(smoke.cardChat ?? '?')}`,
    );
}

export async function runChatCheckpoint(ctx) {
    const { smoke } = ctx;
    if (!smoke.cardChat) return;

    const chatPath = `/api/v1/chats/${ctx.encode(smoke.cardName)}/${ctx.encode(smoke.cardChat)}`;
    const savedForCheckpoint = await ctx.request(chatPath, {
        method: 'PUT',
        body: JSON.stringify({
            messages: [
                { name: smoke.cardName, is_user: false, mes: 'Hello from a searchable smoke greeting.' },
                { name: 'Smoke User', is_user: true, mes: 'Checkpoint probe message one.' },
                { name: smoke.cardName, is_user: false, mes: 'Checkpoint probe message two.' },
            ],
        }),
    });
    ctx.report(
        'PUT /chats/{character}/{file} saves three messages and returns chat_hash',
        savedForCheckpoint.status === 200 &&
            savedForCheckpoint.json?.saved === true &&
            typeof savedForCheckpoint.json?.chat_hash === 'string' &&
            savedForCheckpoint.json.chat_hash.length > 0,
        `hash ${String(savedForCheckpoint.json?.chat_hash ?? '?').slice(0, 12)}`,
    );
    const checkpointed = await ctx.request('/api/v1/chats/checkpoint', {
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
    ctx.report(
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
        const branchChat = await ctx.request(
            `/api/v1/chats/${ctx.encode(smoke.cardName)}/${ctx.encode(branchFile)}`,
        );
        ctx.report(
            'POST /chats/checkpoint branch keeps the full pre-rollback chat',
            branchChat.status === 200 &&
                Array.isArray(branchChat.json?.messages) &&
                branchChat.json.messages.length === 3 &&
                branchChat.json.messages[2]?.mes === 'Checkpoint probe message two.',
            `${branchChat.json?.messages?.length ?? '?'} messages`,
        );
        await ctx.request(`/api/v1/chats/${ctx.encode(smoke.cardName)}/${ctx.encode(branchFile)}`, {
            method: 'DELETE',
        });
    } else {
        ctx.report('POST /chats/checkpoint branch keeps the full pre-rollback chat', false, 'checkpoint did not return a branch_file');
    }
    const afterCheckpoint = await ctx.request(chatPath);
    ctx.report(
        'GET /chats/{character}/{file} after checkpoint returns the truncated chat',
        afterCheckpoint.status === 200 &&
            Array.isArray(afterCheckpoint.json?.messages) &&
            afterCheckpoint.json.messages.length === 2 &&
            afterCheckpoint.json.messages[1]?.mes === 'Checkpoint probe message one.' &&
            afterCheckpoint.json?.chat_hash === checkpointed.json?.chat_hash,
        `${afterCheckpoint.json?.messages?.length ?? '?'} messages`,
    );
}

export async function runBackups(ctx) {
    const { smoke } = ctx;
    if (!smoke.cardChat) {
        if (smoke.cardName) {
            for (const failedName of [
                'POST /backups/create snapshots the temporary chat',
                'GET /backups lists the new chat backup',
                'GET /backups/preview returns recent chat backup messages',
                'POST /backups/restore restores the snapshot and writes a safety backup',
                'DELETE /backups/{backup_id} removes the backup and its safety copy',
            ]) {
                ctx.report(failedName, false, 'chat was not created');
            }
        }
        return;
    }

    const createdBackup = await ctx.request('/api/v1/backups/create', {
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
    ctx.report(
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
        const listedBackups = await ctx.request('/api/v1/backups?scope=chat');
        ctx.report(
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
        const previewedBackup = await ctx.request(`/api/v1/backups/preview?backup_id=${ctx.encode(backupId)}`);
        ctx.report(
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
        const restoredBackup = await ctx.request('/api/v1/backups/restore', {
            method: 'POST',
            body: JSON.stringify({ backup_id: backupId, safety_backup: true }),
        });
        const safetyBackupId =
            typeof restoredBackup.json?.safety_backup_id === 'string'
                ? restoredBackup.json.safety_backup_id
                : null;
        if (safetyBackupId) smoke.backupIds.push(safetyBackupId);
        ctx.report(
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
            const deleted = await ctx.request(`/api/v1/backups/${ctx.encode(id)}`, { method: 'DELETE' });
            if (deleted.status === 200 && deleted.json?.deleted === true) {
                smoke.backupIds = smoke.backupIds.filter((pending) => pending !== id);
            }
            deleteResults.push({ id, deleted });
        }
        const backupsAfterDelete = await ctx.request('/api/v1/backups?scope=chat');
        ctx.report(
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
        ctx.report('GET /backups lists the new chat backup', false, 'backup was not created');
        ctx.report('GET /backups/preview returns recent chat backup messages', false, 'backup was not created');
        ctx.report('POST /backups/restore restores the snapshot and writes a safety backup', false, 'backup was not created');
        ctx.report('DELETE /backups/{backup_id} removes the backup and its safety copy', false, 'backup was not created');
    }
}
