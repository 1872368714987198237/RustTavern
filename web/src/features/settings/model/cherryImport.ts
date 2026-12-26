import { post } from '@/shared/api';
import type {
  CherryImportRequest as GeneratedCherryImportRequest,
  CherryImportResponse as GeneratedCherryImportResponse,
} from '@/generated';

export const CHERRY_ASSISTANT_NAME = '助手';

export type CherryTargetMode = 'auto' | 'assistant';
export type CherryBusyState = 'preview' | 'import' | null;
export type CherryDuplicatePolicy = 'skip' | 'overwrite' | 'duplicate';

export type CherryImportRequest = Omit<GeneratedCherryImportRequest, 'duplicate_policy' | 'data'> & {
  data: unknown;
  duplicate_policy?: CherryDuplicatePolicy | null;
};
export type CherryImportResponse = GeneratedCherryImportResponse;
export type CherryImportItem = GeneratedCherryImportResponse['items'][number];

export const CHERRY_DUPLICATE_POLICIES: readonly {
  value: CherryDuplicatePolicy;
  label: string;
  hint: string;
}[] = [
  { value: 'skip', label: '跳过已有话题', hint: '保留已有聊天，只导入新话题' },
  { value: 'overwrite', label: '覆盖更新', hint: '用备份内容替换已有话题' },
  { value: 'duplicate', label: '另存副本', hint: '已有话题时新建一份副本' },
];

/** `POST /api/v1/import/cherry-studio` — preview (`dry_run`) or actual import. */
export function importCherryStudio(body: CherryImportRequest): Promise<CherryImportResponse> {
  return post<CherryImportResponse>('/import/cherry-studio', body);
}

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

export function cherrySkippedCount(preview: CherryImportResponse | null): number {
  return preview?.skipped_chats ?? 0;
}

export function cherryUpdatedCount(preview: CherryImportResponse | null): number {
  return preview?.updated_chats ?? 0;
}

export function cherryItemActionLabel(action: string | undefined): string {
  if (action === 'skipped') return '跳过';
  if (action === 'updated') return '更新';
  return '新增';
}

/** Completion feedback summary for skipped/updated/imported chats. */
export function cherryImportSummary(result: CherryImportResponse): string {
  const parts: string[] = [];
  if (result.assistants_imported > 0) parts.push(`共 ${result.assistants_imported} 个助手`);
  if ((result.skipped_chats ?? 0) > 0) parts.push(`跳过 ${result.skipped_chats} 个已有话题`);
  if ((result.updated_chats ?? 0) > 0) parts.push(`更新 ${result.updated_chats} 个话题`);
  return parts.join(' · ');
}
