/** Internal record shapes and small helpers for the Pi extension runtime. */

import type {
  PiCommandExecute,
  PiCommandInfo,
  PiExtensionStatus,
  PiExtensionView,
  PiHookEvent,
  PiHookHandler,
  PiRuntimeExtensionInput,
  PiToolExecute,
  PiToolInfo,
} from './piTypes';

export interface ExtensionEntry {
  id: string;
  name: string;
  description: string;
  version: string;
  builtin: boolean;
  enabled: boolean;
  source: string | null;
  loadedSource: string | null;
  status: PiExtensionStatus;
  lastError: string | null;
  tools: Set<string>;
  commands: Set<string>;
  hooks: Map<PiHookEvent, PiHookHandler[]>;
  state: Record<string, unknown>;
  generation: number;
}

export interface RegisteredTool {
  info: PiToolInfo;
  execute: PiToolExecute;
}

export interface RegisteredCommand {
  info: PiCommandInfo;
  execute: PiCommandExecute;
}

export function createEntry(): ExtensionEntry {
  return {
    id: '',
    name: '',
    description: '',
    version: '',
    builtin: false,
    enabled: false,
    source: null,
    loadedSource: null,
    status: 'disabled',
    lastError: null,
    tools: new Set<string>(),
    commands: new Set<string>(),
    hooks: new Map<PiHookEvent, PiHookHandler[]>(),
    state: {},
    generation: 0,
  };
}

export function applyExtensionMeta(
  entry: ExtensionEntry,
  input: PiRuntimeExtensionInput,
  source: string | null,
): void {
  entry.id = input.id;
  entry.name = input.name;
  entry.description = input.description ?? '';
  entry.version = input.version ?? '';
  entry.builtin = input.builtin ?? false;
  entry.enabled = input.enabled;
  entry.source = source;
}

export function toExtensionView(entry: ExtensionEntry): PiExtensionView {
  return {
    id: entry.id,
    name: entry.name,
    description: entry.description,
    version: entry.version,
    builtin: entry.builtin,
    enabled: entry.enabled,
    status: entry.status,
    lastError: entry.lastError,
    tools: [...entry.tools],
    commands: [...entry.commands],
    state: { ...entry.state },
  };
}

export function widgetPayload(detail: unknown): Record<string, unknown> {
  if (!detail || typeof detail !== 'object' || Array.isArray(detail)) return {};
  const record = detail as Record<string, unknown>;
  if (typeof record.acknowledge !== 'function') return record;
  const { acknowledge: _acknowledge, ...payload } = record;
  return payload;
}
