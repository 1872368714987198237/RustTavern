/** Tavern-Helper script-tree APIs (`/api/v1/scripts` + live host cache). */

import { replaceScriptTreesApi } from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import { notifyError } from '../notify';
import type { JsonObject, Script, ScriptButton, ScriptFolder, ScriptTree, ScriptTreesOptions } from '../types';

const TREE_TYPES: ScriptTreesOptions['type'][] = ['global', 'preset', 'character'];

function cloneTrees(trees: ScriptTree[]): ScriptTree[] {
  return JSON.parse(JSON.stringify(trees)) as ScriptTree[];
}

function isScript(node: ScriptTree): node is Script {
  return node.type === 'script';
}

function collectScripts(node: ScriptTree, out: Script[]): void {
  if (isScript(node)) {
    out.push(node);
    return;
  }
  const folder = node as ScriptFolder;
  for (const child of folder.scripts ?? []) collectScripts(child, out);
}

export function getScriptTrees(option: ScriptTreesOptions): ScriptTree[] {
  if (!option || !TREE_TYPES.includes(option.type)) {
    throw new TypeError(`getScriptTrees: type 必须是 ${TREE_TYPES.join(' / ')}`);
  }
  return cloneTrees(getHostState().scriptTrees[option.type] ?? []);
}

export function replaceScriptTrees(script_trees: ScriptTree[], option: ScriptTreesOptions): void {
  if (!option || !TREE_TYPES.includes(option.type)) {
    throw new TypeError(`replaceScriptTrees: type 必须是 ${TREE_TYPES.join(' / ')}`);
  }
  if (!Array.isArray(script_trees)) throw new TypeError('replaceScriptTrees: script_trees 必须是数组');
  const copy = cloneTrees(script_trees);
  useHostContextStore.getState().setScriptTrees(option.type, copy);
  void replaceScriptTreesApi(option.type, copy as unknown as JsonObject[]).catch((error: unknown) =>
    notifyError('保存脚本列表失败', error),
  );
}

export function updateScriptTreesWith(
  updater: (script_trees: ScriptTree[]) => ScriptTree[],
  option: ScriptTreesOptions,
): ScriptTree[];
export function updateScriptTreesWith(
  updater: (script_trees: ScriptTree[]) => Promise<ScriptTree[]>,
  option: ScriptTreesOptions,
): Promise<ScriptTree[]>;
export function updateScriptTreesWith(
  updater: (script_trees: ScriptTree[]) => ScriptTree[] | Promise<ScriptTree[]>,
  option: ScriptTreesOptions,
): ScriptTree[] | Promise<ScriptTree[]> {
  const current = getScriptTrees(option);
  const result = updater(current);
  if (result instanceof Promise) {
    return result.then((next) => {
      replaceScriptTrees(next, option);
      return cloneTrees(next);
    });
  }
  replaceScriptTrees(result, option);
  return cloneTrees(result);
}

export function getAllEnabledScriptButtons(): Record<string, { button_id: string; button_name: string }[]> {
  const host = getHostState();
  const result: Record<string, { button_id: string; button_name: string }[]> = {};
  for (const type of TREE_TYPES) {
    const scripts: Script[] = [];
    for (const node of host.scriptTrees[type] ?? []) collectScripts(node, scripts);
    for (const script of scripts) {
      if (!script.enabled || !script.button?.enabled) continue;
      const buttons = (script.button.buttons ?? []).map((button, index) => ({
        button_id: `${script.id}#${index}`,
        button_name: button.name,
      }));
      if (buttons.length > 0) result[script.id] = buttons;
    }
  }
  return result;
}

export function scriptButtonEventName(scriptId: string, buttonName: string): string {
  return `tavern_helper_button_${scriptId}_${buttonName}`;
}

export function defaultScriptButtons(): ScriptButton[] {
  return [];
}
