/**
 * Built-in Quick Assistant identity and per-topic settings stored in
 * `chat_metadata.extensions.rusttavern`.
 */
import { chatDisplayName } from '@/entities/chat';

export const ASSISTANT_NAME = '助手';
export const ASSISTANT_AVATAR = '__assistant__.png';
export const ASSISTANT_FILE_STEM = '__assistant__';

const RUSTTAVERN_NAMESPACE = 'rusttavern';
const TOPIC_TITLE_KEY = 'topic_title';
const SYSTEM_PROMPT_KEY = 'assistant_system_prompt';

export interface AssistantTopic {
  title: string;
  systemPrompt: string;
}

/** Matches the built-in assistant by display name, avatar or file stem. */
export function isAssistantCharacter(
  character: string | null | undefined,
  avatar?: string | null,
): boolean {
  if (avatar === ASSISTANT_AVATAR || avatar === ASSISTANT_FILE_STEM) return true;
  if (!character) return false;
  return (
    character === ASSISTANT_NAME ||
    character === ASSISTANT_AVATAR ||
    character === ASSISTANT_FILE_STEM
  );
}

export function readAssistantTopic(metadata: unknown): AssistantTopic {
  const root =
    metadata && typeof metadata === 'object' ? (metadata as Record<string, unknown>) : {};
  const extensions =
    root.extensions && typeof root.extensions === 'object'
      ? (root.extensions as Record<string, unknown>)
      : {};
  const namespace =
    extensions[RUSTTAVERN_NAMESPACE] && typeof extensions[RUSTTAVERN_NAMESPACE] === 'object'
      ? (extensions[RUSTTAVERN_NAMESPACE] as Record<string, unknown>)
      : {};
  const rawTitle = namespace[TOPIC_TITLE_KEY];
  const rawPrompt = namespace[SYSTEM_PROMPT_KEY];
  return {
    title: typeof rawTitle === 'string' ? rawTitle : '',
    systemPrompt: typeof rawPrompt === 'string' ? rawPrompt : '',
  };
}

/** Chip label: explicit topic title, else the chat file's display name. */
export function topicDisplayTitle(title: string, chatFileName?: string | null): string {
  const trimmed = title.trim();
  if (trimmed) return trimmed;
  return chatFileName ? chatDisplayName(chatFileName) : '话题设置';
}
