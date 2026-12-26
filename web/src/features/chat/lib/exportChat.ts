/**
 * Chat export helpers: Markdown / JSON serialization and browser download.
 * Pure formatting only — Markdown rendering stays on the Rust backend.
 */
import { chatDisplayName, type Chat, type ChatMessage } from '@/entities/chat';

export interface ExportChatOptions {
  /** Overrides the file-name-derived document title. */
  title?: string;
  /** Include collapsible `extra.reasoning` blocks (default true). */
  includeReasoning?: boolean;
  /** Fixed export timestamp, for deterministic output/tests. */
  exportedAt?: Date;
}

function headingFor(message: ChatMessage): string {
  if (message.is_user) return 'User';
  if (message.is_system) return 'System';
  return 'Character';
}

function reasoningBlock(message: ChatMessage): string {
  if (message.is_user) return '';
  const reasoning = message.extra?.reasoning;
  if (typeof reasoning !== 'string' || !reasoning.trim()) return '';
  return `<details>\n<summary>思考过程</summary>\n\n${reasoning.trim()}\n\n</details>`;
}

function documentTitle(chat: Chat): string {
  const fromFile = chat.file_name ? chatDisplayName(chat.file_name) : '';
  if (fromFile) return fromFile;
  const character = chat.character_name.trim();
  return character ? `${character} 的聊天` : '聊天记录';
}

function formatMessage(message: ChatMessage, includeReasoning: boolean): string {
  const parts = [`### ${headingFor(message)}`];
  const reasoning = includeReasoning ? reasoningBlock(message) : '';
  if (reasoning) parts.push(reasoning);
  parts.push(message.mes.trim() || '（空消息）');
  return parts.join('\n\n');
}

/** Clean Markdown transcript with metadata header and `### User` / `### Character` sections. */
export function formatChatAsMarkdown(chat: Chat, options: ExportChatOptions = {}): string {
  const title = options.title?.trim() || documentTitle(chat);
  const timestamp = (options.exportedAt ?? new Date()).toISOString();
  const includeReasoning = options.includeReasoning ?? true;
  const header = [
    `# ${title}`,
    '',
    `- **角色**: ${chat.character_name || '未知'}`,
    `- **导出时间**: ${timestamp}`,
    `- **消息数**: ${chat.messages.length}`,
  ].join('\n');
  const body =
    chat.messages.length === 0
      ? '_（无消息）_'
      : chat.messages
          .map((message) => formatMessage(message, includeReasoning))
          .join('\n\n---\n\n');
  return `${header}\n\n---\n\n${body}\n`;
}

/** Pretty-printed JSON export of the full chat snapshot. */
export function formatChatAsJson(chat: Chat): string {
  return JSON.stringify(chat, null, 2);
}

/** Triggers a browser Blob download and cleans up the temporary object URL. */
export function downloadTextFile(
  filename: string,
  content: string,
  mimeType = 'text/plain;charset=utf-8',
): void {
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = filename;
  anchor.rel = 'noopener';
  anchor.style.display = 'none';
  document.body.appendChild(anchor);
  try {
    anchor.click();
  } finally {
    anchor.remove();
    URL.revokeObjectURL(url);
  }
}
