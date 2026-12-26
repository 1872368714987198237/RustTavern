export { ExtensionsPanel } from './ui/ExtensionsPanel';
export { ExtensionEditorModal } from './ui/ExtensionEditorModal';
export type { ExtensionEditorModalProps } from './ui/ExtensionEditorModal';

export {
  createExtension,
  deleteExtension,
  getExtension,
  listExtensions,
  patchExtension,
  updateExtension,
} from './api';

export { useExtensionsStore } from './model/extensionsStore';
export { usePiRuntimeSnapshot } from './model/usePiRuntime';
export {
  extensionErrorMessage,
  type PiExtensionCreateInput,
  type PiExtensionDeleteResult,
  type PiExtensionDetail,
  type PiExtensionEditorValue,
  type PiExtensionSummary,
  type PiExtensionUpdateInput,
} from './model/types';

export { PiRuntime, piRuntime, PI_WIDGET_EVENT, isInternalWidgetEvent } from './lib/piRuntime';
export { rollDiceFormula } from './lib/piDice';
export { PiExtensionSourceError, PiRuntimeError, piErrorMessage } from './lib/piErrors';
export {
  compilePiExtension,
  evaluatePiExtension,
  transformPiExtensionSource,
  validatePiExtensionSource,
  type PiSourceValidation,
} from './lib/piSource';
export { PI_EXTENSION_TEMPLATE } from './lib/piTemplate';
export type {
  PiApi,
  PiCommandDefinition,
  PiCommandInfo,
  PiDelegatedTool,
  PiDiceOptions,
  PiDiceResult,
  PiExecutionContext,
  PiExtensionSnapshot,
  PiExtensionStatus,
  PiExtensionView,
  PiHookEvent,
  PiHookHandler,
  PiHookOutcome,
  PiJsonSchema,
  PiReactionMode,
  PiToastLevel,
  PiToolDefinition,
  PiToolExecute,
  PiToolInfo,
} from './lib/piTypes';
