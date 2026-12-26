/** Types shared by the client-side single-file Pi JS extension runtime. */

export type PiReactionMode = 'queue' | 'auto' | 'silent';

export type PiHookEvent =
  | 'widget_event'
  | 'after_message'
  | 'before_prompt'
  | 'state_changed'
  | 'tool_result';

export const PI_HOOK_EVENTS: readonly PiHookEvent[] = [
  'widget_event',
  'after_message',
  'before_prompt',
  'state_changed',
  'tool_result',
];

export type PiToastLevel = 'info' | 'success' | 'warning' | 'error';

export interface PiJsonSchema {
  type: 'object';
  properties?: Record<string, unknown>;
  required?: string[];
  additionalProperties?: boolean;
  [key: string]: unknown;
}

export interface PiExecutionContext {
  extensionId: string;
  extensionName: string;
  [key: string]: unknown;
}

export type PiToolExecute = (
  args: Record<string, unknown>,
  ctx: PiExecutionContext,
) => unknown | Promise<unknown>;

export interface PiToolDefinition {
  name: string;
  description: string;
  parameters?: PiJsonSchema;
  execute: PiToolExecute;
}

export type PiCommandExecute = (
  args: string,
  ctx: PiExecutionContext,
) => unknown | Promise<unknown>;

export interface PiCommandDefinition {
  name: string;
  description: string;
  usage?: string;
  execute: PiCommandExecute;
}

export type PiHookHandler = (payload: unknown, ctx: PiExecutionContext) => unknown | Promise<unknown>;

export interface PiDiceOptions {
  rng?: () => number;
}

export interface PiDiceResult {
  formula: string;
  rolls: number[];
  modifier: number;
  total: number;
}

/** The surface passed to `export default function (pi) { ... }`. */
export interface PiApi {
  registerTool(definition: PiToolDefinition): void;
  registerCommand(definition: PiCommandDefinition): void;
  on(event: PiHookEvent, handler: PiHookHandler): () => void;
  getState(): Record<string, unknown>;
  patchState(patch: Record<string, unknown>, reason?: string): Record<string, unknown>;
  reportEvent(payload: Record<string, unknown>): Promise<unknown>;
  toast(msg: string, level?: PiToastLevel): void;
  rollDice(formula: string, opts?: PiDiceOptions): PiDiceResult;
}

export interface PiToolInfo {
  name: string;
  description: string;
  parameters: PiJsonSchema;
  extensionId: string;
  extensionName: string;
}

export interface PiCommandInfo {
  name: string;
  description: string;
  usage?: string;
  extensionId: string;
  extensionName: string;
}

/** OpenAI-compatible function tool sent as `delegated_tools`. */
export interface PiDelegatedTool {
  type: 'function';
  function: {
    name: string;
    description: string;
    parameters: PiJsonSchema;
  };
}

export type PiExtensionStatus = 'loading' | 'active' | 'disabled' | 'error';

export interface PiExtensionView {
  id: string;
  name: string;
  description: string;
  version: string;
  builtin: boolean;
  enabled: boolean;
  status: PiExtensionStatus;
  lastError: string | null;
  tools: string[];
  commands: string[];
  state: Record<string, unknown>;
}

export interface PiHookOutcome {
  extensionId: string;
  ok: boolean;
  result?: unknown;
  error?: string;
}

export interface PiExtensionSnapshot {
  revision: number;
  extensions: PiExtensionView[];
  tools: PiToolInfo[];
  commands: PiCommandInfo[];
}

/** Loose server shape accepted by `syncFromServer` (summary or detail). */
export interface PiRuntimeExtensionInput {
  id: string;
  name: string;
  description?: string;
  version?: string;
  builtin?: boolean;
  enabled: boolean;
  source?: string;
  last_error?: string | null;
}
