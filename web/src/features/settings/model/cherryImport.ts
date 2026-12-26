import type { CherryImportResponse } from '../api';

export const CHERRY_ASSISTANT_NAME = '助手';

export type CherryTargetMode = 'auto' | 'assistant';
export type CherryBusyState = 'preview' | 'import' | null;

/** Parses a Cherry Studio backup file / pasted text into a JSON object. */
export function parseCherryBackupText(text: string): Record<string, unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error('JSON 格式无效：请检查 Cherry Studio 备份文件内容');
  }
  if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
    throw new Error('Cherry Studio 备份必须是 JSON 对象');
  }
  return parsed as Record<string, unknown>;
}

/** Preview assistant count under the selected target mode. */
export function cherryAssistantCount(
  preview: CherryImportResponse | null,
  mode: CherryTargetMode,
): number {
  if (!preview) return 0;
  if (mode === 'assistant') return preview.items.length > 0 ? 1 : 0;
  return preview.assistants_imported;
}
