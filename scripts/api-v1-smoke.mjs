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
import { createContext } from './smoke/client.mjs';
import * as core from './smoke/core.mjs';
import * as charactersChats from './smoke/characters_chats.mjs';
import * as studio from './smoke/studio.mjs';
import * as generationSync from './smoke/generation_sync.mjs';

const ctx = createContext(process.argv.slice(2));

async function main() {
    console.log(`base: ${ctx.base}`);

    if (!(await core.checkHealth(ctx))) {
        console.log('server unreachable: start a test instance first (see the header of this script)');
        process.exit(2);
    }

    await core.checkGzip(ctx);
    await charactersChats.checkErrorContracts(ctx);
    await studio.checkErrorContracts(ctx);
    await core.checkErrorContracts(ctx);

    await charactersChats.readCharactersAndChats(ctx);
    await studio.readStudio(ctx);
    await core.readSettingsAndRender(ctx);
    await generationSync.writeRenderSnapshot(ctx);
    await core.readMacrosAndVariables(ctx);
    await generationSync.readPromptAndGeneration(ctx);
    await core.readSlash(ctx);
    await studio.prepareConnections(ctx);

    const { smoke, state } = ctx;
    try {
        await studio.runWrites(ctx);
        await generationSync.runToolsAndAssistantInteractive(ctx);
        await charactersChats.runGroups(ctx);
        await charactersChats.runQuickReplies(ctx);
        await charactersChats.runCardCreate(ctx);
        await charactersChats.runCardExportsAndChat(ctx);
        await core.runSearch(ctx);
        await charactersChats.runChatCheckpoint(ctx);
        await generationSync.runCompare(ctx);
        await charactersChats.runBackups(ctx);
        await generationSync.runCherryImport(ctx);
    } finally {
        const cleanupProblems = [];
        if (smoke.profileId) {
            const deleted = await ctx.request(`/api/v1/connections/profiles/${ctx.encode(smoke.profileId)}`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`profile delete HTTP ${deleted.status}`);
            smoke.profileId = null;
        }
        if (smoke.secretId) {
            const deleted = await ctx.request(`/api/v1/secrets/${ctx.encode('api_key_custom')}/${ctx.encode(smoke.secretId)}`, {
                method: 'DELETE',
            });
            if (deleted.status !== 200) cleanupProblems.push(`secret delete HTTP ${deleted.status}`);
            smoke.secretId = null;
        }
        if (smoke.extensionId) {
            const deleted = await ctx.request(`/api/v1/extensions/${ctx.encode(smoke.extensionId)}`, {
                method: 'DELETE',
            });
            if (deleted.status !== 200) cleanupProblems.push(`extension delete HTTP ${deleted.status}`);
            smoke.extensionId = null;
        }
        for (const generationId of smoke.compareGenerations) {
            await ctx.request('/api/v1/generation/abort', { method: 'POST', body: JSON.stringify({ generation_id: generationId }) });
        }
        smoke.compareGenerations = [];
        for (const profileId of [...smoke.compareProfileIds]) {
            const deleted = await ctx.request(`/api/v1/connections/profiles/${ctx.encode(profileId)}`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`compare profile delete HTTP ${deleted.status}`);
            smoke.compareProfileIds = smoke.compareProfileIds.filter((id) => id !== profileId);
        }
        if (smoke.groupId) {
            const deleted = await ctx.request(`/api/v1/groups/${ctx.encode(smoke.groupId)}`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`group delete HTTP ${deleted.status}`);
            smoke.groupId = null;
        }
        if (smoke.quickReplyName) {
            const deleted = await ctx.request(`/api/v1/quick-replies/${ctx.encode(smoke.quickReplyName)}`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`quick reply delete HTTP ${deleted.status}`);
            smoke.quickReplyName = null;
        }
        for (const backupId of [...smoke.backupIds]) {
            const deleted = await ctx.request(`/api/v1/backups/${ctx.encode(backupId)}`, { method: 'DELETE' });
            if (deleted.status !== 200 && deleted.status !== 404) {
                cleanupProblems.push(`backup delete HTTP ${deleted.status}`);
            }
            smoke.backupIds = smoke.backupIds.filter((id) => id !== backupId);
        }
        if (smoke.cardName) {
            const deleted = await ctx.request(`/api/v1/characters/${ctx.encode(smoke.cardName)}?delete_chats=true`, { method: 'DELETE' });
            if (deleted.status !== 200) cleanupProblems.push(`card delete HTTP ${deleted.status}`);
            smoke.cardName = null;
            smoke.cardChat = null;
        }
        if (state.previousActiveProfileId) {
            const reactivated = await ctx.request(`/api/v1/connections/profiles/${ctx.encode(state.previousActiveProfileId)}/activate`, {
                method: 'POST',
            });
            if (reactivated.status !== 200 || reactivated.json?.active_profile_id !== state.previousActiveProfileId) {
                cleanupProblems.push(`original profile activate HTTP ${reactivated.status}`);
            }
        }
        if (state.previousSettings && typeof state.previousSettings === 'object') {
            const restored = await ctx.request('/api/v1/settings', {
                method: 'PATCH',
                body: JSON.stringify({ patch: ctx.connectionSettingsPatch(state.previousSettings) }),
            });
            if (restored.status !== 200) cleanupProblems.push(`connection settings restore HTTP ${restored.status}`);
        }
        const connectionsAfter = await ctx.request('/api/v1/connections');
        if (connectionsAfter.status !== 200) {
            cleanupProblems.push(`connections after cleanup HTTP ${connectionsAfter.status}`);
        } else {
            if (connectionsAfter.json?.profiles?.some((profile) => typeof profile.name === 'string' && profile.name.startsWith('Smoke Connection'))) {
                cleanupProblems.push('smoke profile remains');
            }
            if (connectionsAfter.json?.active_profile_id !== state.previousActiveProfileId) {
                cleanupProblems.push(`active profile not restored: ${String(connectionsAfter.json?.active_profile_id)}`);
            }
        }
        const secretsAfterCleanup = await ctx.request('/api/v1/secrets?key=api_key_custom');
        if (secretsAfterCleanup.status !== 200) {
            cleanupProblems.push(`secrets after cleanup HTTP ${secretsAfterCleanup.status}`);
        } else if (secretsAfterCleanup.json?.items?.some((item) => item.label === 'Smoke Test')) {
            cleanupProblems.push('smoke secret remains');
        }
        if (smoke.assistantChat) {
            const deletedChat = await ctx.request(
                `/api/v1/chats/${ctx.encode(smoke.assistantName)}/${ctx.encode(smoke.assistantChat)}`,
                { method: 'DELETE' },
            );
            if (deletedChat.status !== 200) cleanupProblems.push(`assistant chat delete HTTP ${deletedChat.status}`);
        }
        if (smoke.assistantCharacterCreated) {
            const deletedCard = await ctx.request(`/api/v1/characters/${ctx.encode('__assistant__.png')}?delete_chats=true`, {
                method: 'DELETE',
            });
            if (deletedCard.status !== 200) cleanupProblems.push(`assistant card delete HTTP ${deletedCard.status}`);
        }
        const extensionsAfterCleanup = await ctx.request('/api/v1/extensions');
        if (extensionsAfterCleanup.status !== 200) {
            cleanupProblems.push(`extensions after cleanup HTTP ${extensionsAfterCleanup.status}`);
        } else if (
            extensionsAfterCleanup.json?.extensions?.some(
                (extension) => typeof extension.name === 'string' && extension.name.startsWith('Smoke Extension'),
            )
        ) {
            cleanupProblems.push('smoke extension remains');
        }
        ctx.report(
            'Wave A/B/C smoke cleanup leaves no test profile, secret, extension, group, quick reply, card, or topic chat behind',
            cleanupProblems.length === 0,
            cleanupProblems.join('; '),
        );
    }

    await generationSync.checkEvents(ctx);

    const summary = `${ctx.results.length - ctx.failures}/${ctx.results.length} checks passed`;
    console.log(summary);
    if (ctx.args.json) {
        fs.writeFileSync(ctx.args.json, JSON.stringify({ base: ctx.base, at: new Date().toISOString(), results: ctx.results }, null, 2) + '\n');
    }
    process.exit(ctx.failures === 0 ? 0 : 1);
}

main().catch((error) => {
    console.error(error);
    process.exit(2);
});
