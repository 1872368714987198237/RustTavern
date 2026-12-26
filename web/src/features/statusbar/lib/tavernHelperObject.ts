/**
 * Complete non-MVU Tavern-Helper 4.9.3 surface installed as `window.TavernHelper`.
 * Every function of `docs/frontend/statusbar-runtime/api-catalog.md` except the
 * MVU namespace / MvuData is present here.
 */

import * as audio from './audioPlayer';
import * as chat from './chatAndGenApi';
import * as events from './eventBus';
import { iframe_events, tavern_events } from './eventTables';
import * as resources from './resourcesApi';
import * as variables from './variablesApi';

export function createTavernHelperObject() {
  return {
    /* audio */
    playAudio: audio.playAudio,
    pauseAudio: audio.pauseAudio,
    getAudioList: audio.getAudioList,
    replaceAudioList: audio.replaceAudioList,
    appendAudioList: audio.appendAudioList,
    getAudioSettings: audio.getAudioSettings,
    setAudioSettings: audio.setAudioSettings,
    getCurrentAudio: audio.getCurrentAudio,
    /* builtin + constants */
    builtin: resources.builtin,
    placeholder_prompt_default_order: resources.placeholder_prompt_default_order,
    builtin_prompt_default_order: resources.builtin_prompt_default_order,
    default_preset: resources.default_preset,
    iframe_events,
    tavern_events,
    /* character */
    getCharacterNames: resources.getCharacterNames,
    getCharacterIds: resources.getCharacterIds,
    getCurrentCharacterName: resources.getCurrentCharacterName,
    getCurrentCharacterId: resources.getCurrentCharacterId,
    createCharacter: resources.createCharacter,
    createOrReplaceCharacter: resources.createOrReplaceCharacter,
    deleteCharacter: resources.deleteCharacter,
    getCharacter: resources.getCharacter,
    replaceCharacter: resources.replaceCharacter,
    updateCharacterWith: resources.updateCharacterWith,
    /* raw_character */
    RawCharacter: resources.RawCharacter,
    getCharData: resources.getCharData,
    getCharAvatarPath: resources.getCharAvatarPath,
    getChatHistoryBrief: resources.getChatHistoryBrief,
    getChatHistoryDetail: resources.getChatHistoryDetail,
    /* chat_message */
    getChatMessages: chat.getChatMessages,
    setChatMessages: chat.setChatMessages,
    createChatMessages: chat.createChatMessages,
    deleteChatMessages: chat.deleteChatMessages,
    rotateChatMessages: chat.rotateChatMessages,
    /* displayed_message */
    retrieveDisplayedMessage: chat.retrieveDisplayedMessage,
    formatAsDisplayedMessage: chat.formatAsDisplayedMessage,
    refreshOneMessage: chat.refreshOneMessage,
    /* extension */
    isAdmin: resources.isAdmin,
    getTavernHelperExtensionId: resources.getTavernHelperExtensionId,
    getExtensionType: resources.getExtensionType,
    getExtensionInstallationInfo: resources.getExtensionInstallationInfo,
    isInstalledExtension: resources.isInstalledExtension,
    installExtension: resources.installExtension,
    uninstallExtension: resources.uninstallExtension,
    reinstallExtension: resources.reinstallExtension,
    updateExtension: resources.updateExtension,
    /* generate */
    getProxyPresetNames: chat.getProxyPresetNames,
    generate: chat.generate,
    generateRaw: chat.generateRaw,
    getModelList: chat.getModelList,
    stopGenerationById: chat.stopGenerationById,
    stopAllGeneration: chat.stopAllGeneration,
    /* global */
    initializeGlobal: resources.initializeGlobal,
    waitGlobalInitialized: resources.waitGlobalInitialized,
    /* import_raw */
    importRawCharacter: resources.importRawCharacter,
    importRawChat: resources.importRawChat,
    importRawPreset: resources.importRawPreset,
    importRawWorldbook: resources.importRawWorldbook,
    importRawTavernRegex: resources.importRawTavernRegex,
    /* inject */
    injectPrompts: chat.injectPrompts,
    uninjectPrompts: chat.uninjectPrompts,
    /* lorebook + lorebook_entry */
    getLorebookSettings: resources.getLorebookSettings,
    setLorebookSettings: resources.setLorebookSettings,
    getLorebooks: resources.getLorebooks,
    deleteLorebook: resources.deleteLorebook,
    createLorebook: resources.createLorebook,
    getCharLorebooks: resources.getCharLorebooks,
    getCurrentCharPrimaryLorebook: resources.getCurrentCharPrimaryLorebook,
    setCurrentCharLorebooks: resources.setCurrentCharLorebooks,
    getChatLorebook: resources.getChatLorebook,
    setChatLorebook: resources.setChatLorebook,
    getOrCreateChatLorebook: resources.getOrCreateChatLorebook,
    getLorebookEntries: resources.getLorebookEntries,
    replaceLorebookEntries: resources.replaceLorebookEntries,
    updateLorebookEntriesWith: resources.updateLorebookEntriesWith,
    setLorebookEntries: resources.setLorebookEntries,
    createLorebookEntries: resources.createLorebookEntries,
    deleteLorebookEntries: resources.deleteLorebookEntries,
    /* macro_like */
    registerMacroLike: resources.registerMacroLike,
    unregisterMacroLike: resources.unregisterMacroLike,
    /* persona */
    getPersonaNames: resources.getPersonaNames,
    getPersonaIds: resources.getPersonaIds,
    getCurrentPersonaName: resources.getCurrentPersonaName,
    getCurrentPersonaId: resources.getCurrentPersonaId,
    getPersonaAvatarPath: resources.getPersonaAvatarPath,
    getPersona: resources.getPersona,
    createPersona: resources.createPersona,
    createOrReplacePersona: resources.createOrReplacePersona,
    deletePersona: resources.deletePersona,
    replacePersona: resources.replacePersona,
    updatePersonaWith: resources.updatePersonaWith,
    /* preset */
    isPresetNormalPrompt: resources.isPresetNormalPrompt,
    isPresetSystemPrompt: resources.isPresetSystemPrompt,
    isPresetPlaceholderPrompt: resources.isPresetPlaceholderPrompt,
    getPresetNames: resources.getPresetNames,
    getLoadedPresetName: resources.getLoadedPresetName,
    loadPreset: resources.loadPreset,
    getPreset: resources.getPreset,
    createPreset: resources.createPreset,
    createOrReplacePreset: resources.createOrReplacePreset,
    deletePreset: resources.deletePreset,
    renamePreset: resources.renamePreset,
    replacePreset: resources.replacePreset,
    updatePresetWith: resources.updatePresetWith,
    setPreset: resources.setPreset,
    /* script */
    getAllEnabledScriptButtons: resources.getAllEnabledScriptButtons,
    getScriptTrees: resources.getScriptTrees,
    replaceScriptTrees: resources.replaceScriptTrees,
    updateScriptTreesWith: resources.updateScriptTreesWith,
    /* slash */
    triggerSlash: chat.triggerSlash,
    /* tavern_regex */
    formatAsTavernRegexedString: chat.formatAsTavernRegexedString,
    isCharacterTavernRegexesEnabled: resources.isCharacterTavernRegexesEnabled,
    getTavernRegexes: resources.getTavernRegexes,
    replaceTavernRegexes: resources.replaceTavernRegexes,
    updateTavernRegexesWith: resources.updateTavernRegexesWith,
    /* util */
    substitudeMacros: chat.substitudeMacros,
    getLastMessageId: chat.getLastMessageId,
    errorCatched: chat.errorCatched,
    getMessageId: chat.getMessageId,
    /* variables */
    getVariables: variables.getVariables,
    replaceVariables: variables.replaceVariables,
    updateVariablesWith: variables.updateVariablesWith,
    insertOrAssignVariables: variables.insertOrAssignVariables,
    insertVariables: variables.insertVariables,
    deleteVariable: variables.deleteVariable,
    registerVariableSchema: variables.registerVariableSchema,
    /* version */
    getTavernHelperVersion: resources.getTavernHelperVersion,
    getTavernVersion: resources.getTavernVersion,
    /* worldbook */
    getWorldbookNames: resources.getWorldbookNames,
    getGlobalWorldbookNames: resources.getGlobalWorldbookNames,
    rebindGlobalWorldbooks: resources.rebindGlobalWorldbooks,
    getCharWorldbookNames: resources.getCharWorldbookNames,
    rebindCharWorldbooks: resources.rebindCharWorldbooks,
    getChatWorldbookName: resources.getChatWorldbookName,
    rebindChatWorldbook: resources.rebindChatWorldbook,
    getOrCreateChatWorldbook: resources.getOrCreateChatWorldbook,
    getWorldbook: resources.getWorldbook,
    createWorldbook: resources.createWorldbook,
    createOrReplaceWorldbook: resources.createOrReplaceWorldbook,
    deleteWorldbook: resources.deleteWorldbook,
    replaceWorldbook: resources.replaceWorldbook,
    updateWorldbookWith: resources.updateWorldbookWith,
    createWorldbookEntries: resources.createWorldbookEntries,
    deleteWorldbookEntries: resources.deleteWorldbookEntries,
    /* iframe (script / util / variables) */
    getButtonEvent: resources.getButtonEvent,
    getScriptButtons: resources.getScriptButtons,
    replaceScriptButtons: resources.replaceScriptButtons,
    updateScriptButtonsWith: resources.updateScriptButtonsWith,
    appendInexistentScriptButtons: resources.appendInexistentScriptButtons,
    getScriptName: resources.getScriptName,
    getScriptInfo: resources.getScriptInfo,
    replaceScriptInfo: resources.replaceScriptInfo,
    getScriptWorldbookName: resources.getScriptWorldbookName,
    reloadIframe: resources.reloadIframe,
    getIframeName: resources.getIframeName,
    getCurrentMessageId: resources.getCurrentMessageId,
    getScriptId: resources.getScriptId,
    getAllVariables: resources.getAllVariables,
    /* events */
    eventOn: events.eventOn,
    eventOnButton: events.eventOnButton,
    eventMakeLast: events.eventMakeLast,
    eventMakeFirst: events.eventMakeFirst,
    eventOnce: events.eventOnce,
    eventEmit: events.eventEmit,
    eventEmitAndWait: events.eventEmitAndWait,
    eventRemoveListener: events.eventRemoveListener,
    eventClearEvent: events.eventClearEvent,
    eventClearListener: events.eventClearListener,
    eventClearAll: events.eventClearAll,
  } as const;
}

