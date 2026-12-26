/** Chat + generation API barrel (split into `chatMessagesApi`, `chatDisplayApi`, `generationApi`). */

export {
  createChatMessages,
  deleteChatMessages,
  getChatMessages,
  getLastMessageId,
  getMessageId,
  rotateChatMessages,
  setChatMessages,
} from './chatMessagesApi';

export {
  errorCatched,
  formatAsDisplayedMessage,
  formatAsTavernRegexedString,
  refreshOneMessage,
  retrieveDisplayedMessage,
  substitudeMacros,
} from './chatDisplayApi';

export {
  generate,
  generateRaw,
  getModelList,
  getProxyPresetNames,
  injectPrompts,
  stopAllGeneration,
  stopGenerationById,
  triggerSlash,
  uninjectPrompts,
} from './generationApi';
