/**
 * Tavern-Helper variable scopes (global / character / chat / preset / message /
 * script / extension). Reads are synchronous from the live host snapshot;
 * mutations update the snapshot immediately and persist to `/api/v1/variables`.
 */

import { cloneDeep, defaultsDeep, has, merge, toPath, unset } from 'lodash-es';
import { saveVariablesToApi } from '../api';
import { getHostState, resolveHostMessageIndex, useHostContextStore } from '../model/hostContext';
import type { HostVariables } from '../model/hostTypes';
import { notifyError } from './notify';
import type { DeleteVariableResult, JsonObject, VariableOption } from './types';

type ScopeBucket = 'global' | 'character' | 'chat' | 'preset' | 'messages' | 'scripts' | 'extensions';

interface VariableTarget {
  bucket: ScopeBucket;
  key?: string;
  messageId?: number;
  scriptId?: string;
  extensionId?: string;
}

const DEFAULT_OPTION: VariableOption = { type: 'chat' };
const schemas = new Map<string, unknown>();

function resolveTarget(option: VariableOption): VariableTarget {
  switch (option.type) {
    case 'global':
    case 'character':
    case 'chat':
    case 'preset':
      return { bucket: option.type };
    case 'message': {
      const messages = getHostState().messages;
      if (option.message_id === 'latest' || option.message_id === undefined) {
        if (messages.length === 0) return { bucket: 'messages', key: '-1', messageId: -1 };
        const id = messages.length - 1;
        return { bucket: 'messages', key: String(id), messageId: id };
      }
      const id = resolveHostMessageIndex(option.message_id);
      return { bucket: 'messages', key: String(id), messageId: id };
    }
    case 'script':
      return { bucket: 'scripts', key: option.script_id ?? 'default', scriptId: option.script_id ?? 'default' };
    case 'extension':
      return { bucket: 'extensions', key: option.extension_id, extensionId: option.extension_id };
  }
}

function readTarget(target: VariableTarget): JsonObject {
  const variables = getHostState().variables;
  if (target.bucket === 'messages' || target.bucket === 'scripts' || target.bucket === 'extensions') {
    const value = target.key === undefined ? undefined : variables[target.bucket][target.key];
    return cloneDeep(value ?? {});
  }
  return cloneDeep(variables[target.bucket] ?? {});
}

function writeTarget(target: VariableTarget, value: JsonObject): void {
  if (target.bucket === 'messages' && target.key === undefined) return;
  if (target.key !== undefined) {
    useHostContextStore.getState().setVariableScope(target.bucket, value, target.key);
  } else {
    useHostContextStore.getState().setVariableScope(target.bucket, value);
  }
  persistVariableTarget(target, value);
}

function persistVariableTarget(target: VariableTarget, value: JsonObject): void {
  const host = getHostState();
  const scope = target.bucket === 'messages' ? 'message'
    : target.bucket === 'scripts' ? 'script'
    : target.bucket === 'extensions' ? 'extension'
    : target.bucket;
  void saveVariablesToApi({
    scope,
    variables: value,
    character: host.currentCharacter ?? undefined,
    chat: host.chatFileName ?? undefined,
    preset: host.loadedPreset || undefined,
    message_id: target.messageId !== undefined && target.messageId >= 0 ? target.messageId : undefined,
    script_id: target.scriptId,
    extension_id: target.extensionId,
  }).catch((error: unknown) => notifyError('保存变量失败', error));
}

function assertObject(value: unknown, label: string): asserts value is JsonObject {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) {
    throw new TypeError(`${label} 必须是普通对象`);
  }
}

/** `getVariables` — a clone of the requested scope's variable table. */
export function getVariables(option: VariableOption = DEFAULT_OPTION): JsonObject {
  if (option.type === 'character' && getHostState().currentCharacter === null) {
    throw new Error('没有打开的角色卡，无法读取角色变量');
  }
  return readTarget(resolveTarget(option));
}

/** `replaceVariables` — replace the whole table of the requested scope. */
export function replaceVariables(variables: JsonObject, option: VariableOption = DEFAULT_OPTION): void {
  assertObject(variables, 'variables');
  writeTarget(resolveTarget(option), cloneDeep(variables));
}

export function updateVariablesWith(
  updater: (variables: JsonObject) => JsonObject,
  option?: VariableOption,
): JsonObject;
export function updateVariablesWith(
  updater: (variables: JsonObject) => Promise<JsonObject>,
  option?: VariableOption,
): Promise<JsonObject>;
export function updateVariablesWith(
  updater: (variables: JsonObject) => JsonObject | Promise<JsonObject>,
  option: VariableOption = DEFAULT_OPTION,
): JsonObject | Promise<JsonObject> {
  const current = getVariables(option);
  const result = updater(current);
  if (result instanceof Promise) {
    return result.then((next) => {
      assertObject(next, 'variables');
      writeTarget(resolveTarget(option), cloneDeep(next));
      return cloneDeep(next);
    });
  }
  assertObject(result, 'variables');
  writeTarget(resolveTarget(option), cloneDeep(result));
  return cloneDeep(result);
}

/** Deep-merge `variables` over the current table (existing leaves are overwritten). */
export function insertOrAssignVariables(
  variables: JsonObject,
  option: VariableOption = DEFAULT_OPTION,
): JsonObject {
  assertObject(variables, 'variables');
  const current = getVariables(option);
  const target = resolveTarget(option);
  const next = merge(current, cloneDeep(variables)) as JsonObject;
  writeTarget(target, next);
  return cloneDeep(next);
}

/** Deep fill: existing keys win, missing keys are inserted from `variables`. */
export function insertVariables(variables: JsonObject, option: VariableOption = DEFAULT_OPTION): JsonObject {
  assertObject(variables, 'variables');
  const current = getVariables(option);
  const target = resolveTarget(option);
  const next = defaultsDeep(current, cloneDeep(variables)) as JsonObject;
  writeTarget(target, next);
  return cloneDeep(next);
}

/** Delete one nested path (`a.b.0.c`); missing paths are a no-op. */
export function deleteVariable(
  variable_path: string,
  option: VariableOption = DEFAULT_OPTION,
): DeleteVariableResult {
  const current = getVariables(option);
  const deleteOccurred = has(current, toPath(variable_path));
  if (deleteOccurred) {
    unset(current, toPath(variable_path));
    writeTarget(resolveTarget(option), current);
  }
  return { variables: cloneDeep(current), delete_occurred: deleteOccurred };
}

export function registerVariableSchema(
  schema: unknown,
  option: { type: 'global' | 'preset' | 'character' | 'chat' | 'message' },
): void {
  schemas.set(option.type, schema);
}

export function getRegisteredVariableSchema(type: string): unknown {
  return schemas.get(type);
}

/** Merged view: global → character → chat → every message floor up to `endMessageId`. */
export function getAllVariables(endMessageId?: number | null): JsonObject {
  const host = getHostState();
  const variables: HostVariables = host.variables;
  const merged = merge({}, cloneDeep(variables.global), cloneDeep(variables.character), cloneDeep(variables.chat)) as JsonObject;
  const lastId = endMessageId === undefined || endMessageId === null
    ? host.messages.length - 1
    : Math.min(endMessageId, host.messages.length - 1);
  for (let id = 0; id <= lastId; id += 1) {
    merge(merged, cloneDeep(variables.messages[String(id)] ?? {}));
  }
  return merged;
}

export function getAllVariablesForIframe(messageId?: number | null): JsonObject {
  return getAllVariables(messageId ?? null);
}

export function resetVariableSchemasForTests(): void {
  schemas.clear();
}

export { resolveHostMessageIndex };
