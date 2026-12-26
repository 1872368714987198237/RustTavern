export { StatusBarFrame } from './ui/StatusBarFrame';
export type { StatusBarFrameProps } from './ui/StatusBarFrame';

export * from './api';
export * from './lib/eventBus';
export * from './lib/eventTables';
export * from './lib/audioPlayer';
export * from './lib/chatAndGenApi';
export * from './lib/resourcesApi';
export * from './lib/installHostGlobals';
export * from './lib/prelude';
export * from './lib/rustTavernGlobal';
export {
  getAllVariables,
  getAllVariablesForIframe,
  getVariables,
  insertOrAssignVariables,
  insertVariables,
  replaceVariables,
  deleteVariable,
  registerVariableSchema,
  resetVariableSchemasForTests,
  updateVariablesWith,
} from './lib/variablesApi';
export type * from './lib/types';

export {
  createEmptyVariables,
  getHostMessage,
  getHostMessages,
  getHostState,
  getLastMessageIdFromHost,
  resetHostContext,
  resolveHostMessageIndex,
  syncHostSnapshot,
  useHostContextStore,
} from './model/hostContext';
export type { HostContextState } from './model/hostContext';
export type { HostChatMessage, HostSettings, HostSnapshot, HostVariables } from './model/hostTypes';
