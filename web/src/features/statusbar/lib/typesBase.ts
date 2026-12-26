/** Core public types of the Tavern-Helper (酒馆助手 4.9.3) compatibility surface. */

export type JsonObject = Record<string, unknown>;
export type DeepPartial<T> = { [K in keyof T]?: T[K] extends object ? DeepPartial<T[K]> : T[K] };

/* ── Variables ─────────────────────────────────────────────────────────── */

export type VariableOption =
  | { type: 'chat' | 'preset' | 'global' }
  | { type: 'character' }
  | { type: 'message'; message_id?: number | 'latest' }
  | { type: 'script'; script_id?: string }
  | { type: 'extension'; extension_id: string };

export interface DeleteVariableResult {
  variables: JsonObject;
  delete_occurred: boolean;
}

/* ── Chat messages ─────────────────────────────────────────────────────── */

export type ChatRole = 'system' | 'assistant' | 'user';

export interface ChatMessage {
  message_id: number;
  name: string;
  role: ChatRole;
  is_hidden: boolean;
  message: string;
  data: JsonObject;
  extra: JsonObject;
}

export interface ChatMessageSwiped {
  message_id: number;
  name: string;
  role: ChatRole;
  is_hidden: boolean;
  swipe_id: number;
  swipes: string[];
  swipes_data: JsonObject[];
  swipes_info: JsonObject[];
}

export interface GetChatMessagesOption {
  role?: 'all' | ChatRole;
  hide_state?: 'all' | 'hidden' | 'unhidden';
  include_swipes?: boolean;
}

export interface SetChatMessagesOption {
  refresh?: 'none' | 'affected' | 'all';
}

export interface ChatMessageCreating {
  name?: string;
  role: ChatRole;
  is_hidden?: boolean;
  message: string;
  data?: JsonObject;
  extra?: JsonObject;
}

export interface CreateChatMessagesOption extends SetChatMessagesOption {
  insert_at?: number | 'end';
  insert_before?: number | 'end';
}

/* ── Audio ─────────────────────────────────────────────────────────────── */

export type AudioChannel = 'bgm' | 'ambient';
export interface Audio { title: string; url: string }
export interface AudioWithOptionalTitle { title?: string; url: string }
export interface AudioSettings {
  enabled: boolean;
  mode: 'repeat_one' | 'repeat_all' | 'shuffle' | 'play_one_and_stop';
  muted: boolean;
  volume: number;
}
export interface CurrentAudio { src: string; title: string; playing: boolean; progress: number }

/* ── Events ────────────────────────────────────────────────────────────── */

export interface EventOnReturn { stop: () => void }

/* ── Character & persona ───────────────────────────────────────────────── */

export interface PersonaConnection { type: 'character' | 'group'; id: string }
export interface Persona {
  avatar_id: string;
  avatar: string | Blob;
  name: string;
  title: string;
  description: string;
  position: number;
  depth: number;
  role: number;
  lorebook: string;
  connections: PersonaConnection[];
  is_default: boolean;
}
