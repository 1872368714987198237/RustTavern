/**
 * Design-prototype fixtures and the one honest "not wired yet" notice.
 * Nothing here is user data. Delete this file when real features replace the slots.
 */
import type { ReactNode } from 'react';
import { toast } from '@/shared/model/uiStore';

export const DEMO_CHARACTER = { name: '青岚', tag: '剧情', subtitle: '示例角色 · 第 3 章', hue: 262 } as const;

export interface DemoMessage {
  id: string;
  side: 'left' | 'right';
  content: ReactNode;
}

export const DEMO_MESSAGES: readonly DemoMessage[] = [
  { id: 'm1', side: 'left', content: <><em>雨后的巷口，路灯把水洼照成一片碎金。青岚撑着伞立在檐下，回头望向你。</em></> },
  { id: 'm2', side: 'right', content: '抱歉，来晚了。路上遇到点事。' },
  { id: 'm3', side: 'left', content: <><q>没事。</q><em>她把伞往你这边偏了偏，语气很轻。</em><q>走吧，我带你去个地方。</q></> },
  { id: 'm4', side: 'right', content: '去哪儿？' },
  { id: 'm5', side: 'left', content: <q>到了你就知道了。</q> },
];

export const DEMO_CHATS: readonly { id: string; name: string; preview: string; time: string; hue: number }[] = [
  { id: 'c1', name: '青岚', preview: '“到了你就知道了。”', time: '刚刚', hue: 262 },
  { id: 'c2', name: '白露', preview: '茶还热着，先坐下说。', time: '12:30', hue: 190 },
  { id: 'c3', name: '玄夜', preview: '城门的灯今晚不会亮。', time: '昨天', hue: 232 },
  { id: 'c4', name: '火霓', preview: '再比一场？', time: '周四', hue: 14 },
  { id: 'c5', name: '云阙', preview: '山上的雪化了一半。', time: '周一', hue: 150 },
];

export interface DemoCharacter {
  name: string;
  tagline: string;
  tags: readonly string[];
  hue: number;
}

export const DEMO_CHARACTERS: readonly DemoCharacter[] = [
  { name: '青岚', tagline: '旧巷里撑伞等你的人', tags: ['古风', '剧情'], hue: 262 },
  { name: '白露', tagline: '茶馆掌柜，什么都听过', tags: ['温柔', '日常'], hue: 190 },
  { name: '玄夜', tagline: '守着不亮灯的城门', tags: ['悬疑', '慢热'], hue: 232 },
  { name: '火霓', tagline: '比武场上从不认输', tags: ['热血', '竞技'], hue: 14 },
  { name: '苏合', tagline: '走南闯北的药商', tags: ['冒险'], hue: 96 },
  { name: '洛枳', tagline: '藏书楼的守夜人', tags: ['文静', '知性'], hue: 320 },
  { name: '云阙', tagline: '雪山上的引路人', tags: ['幻想'], hue: 150 },
  { name: '小满', tagline: '巷口面包店的学徒', tags: ['日常', '治愈'], hue: 38 },
];

export interface DemoConnection {
  id: string;
  name: string;
  model: string;
  color: string;
  status: 'ready' | 'check';
}

export const DEMO_CONNECTIONS: readonly DemoConnection[] = [
  { id: 'c1', name: 'DeepSeek', model: 'deepseek-chat', color: '#4d6bfe', status: 'ready' },
  { id: 'c2', name: 'Qwen', model: 'qwen-plus', color: '#6b5bff', status: 'ready' },
  { id: 'c3', name: 'Anthropic', model: 'claude-sonnet', color: '#d97757', status: 'check' },
  { id: 'c4', name: 'Google', model: 'gemini-flash', color: '#34a853', status: 'check' },
];

export const DEMO_PRESET_NAMES: readonly string[] = ['Default', '角色扮演', '长文续写', '极简'];

export const DEMO_PRESET_ROWS: readonly { id: string; label: string; on: boolean }[] = [
  { id: 'main', label: 'Main Prompt', on: true },
  { id: 'world-before', label: 'World Info (before)', on: true },
  { id: 'char-description', label: 'Char Description', on: true },
  { id: 'persona', label: 'Persona Description', on: true },
  { id: 'history', label: 'Chat History', on: true },
  { id: 'author-note', label: "Author's Note", on: false },
  { id: 'world-after', label: 'World Info (after)', on: true },
];

/** Every demo action without a write endpoint says so instead of pretending. */
export function demoNotice(what: string): void {
  toast.info('设计原型', { description: `${what}需要对应的写入端点，尚未接入。` });
}
