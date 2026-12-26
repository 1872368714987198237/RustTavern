import { describe, expect, it } from 'vitest';
import { ApiError } from '@/shared/api';
import type { Character, CharacterSummary } from '@/entities/character';
import {
  characterDraftToUpdate,
  collectTags,
  describeError,
  filterCharacters,
  parseTagList,
  toCharacterDraft,
} from './useCharacterQueries';

const SUMMARIES: CharacterSummary[] = [
  {
    name: '黑杰克',
    avatar: '黑杰克.png',
    tags: ['验收夹具', '小游戏'],
    creator: 'RustTavern 重构',
    creator_notes: '午夜的荷官',
  },
  { name: 'Alice', avatar: '', tags: ['古风', '剧情'], creator: 'Tester' },
];

const FULL_CARD: Character = {
  ...SUMMARIES[0]!,
  description: '地下赌场荷官',
  personality: '沉稳',
  scenario: '牌桌',
  first_mes: '欢迎光临',
  mes_example: '',
  creator_notes: '午夜的荷官',
  system_prompt: '',
  post_history_instructions: '',
  alternate_greetings: [],
  creator: 'RustTavern 重构',
  character_version: '1.0',
  extensions: null,
};

describe('character filters', () => {
  it('collects unique trimmed tags in first-seen order', () => {
    expect(collectTags([...SUMMARIES, { name: 'B', avatar: '', tags: [' 古风 ', ''] }])).toEqual([
      '验收夹具',
      '小游戏',
      '古风',
      '剧情',
    ]);
  });

  it('searches name, tags, creator and notes case-insensitively', () => {
    expect(filterCharacters(SUMMARIES, { query: 'alice', tag: null }).map((c) => c.name)).toEqual([
      'Alice',
    ]);
    expect(filterCharacters(SUMMARIES, { query: '荷官', tag: null }).map((c) => c.name)).toEqual([
      '黑杰克',
    ]);
    expect(filterCharacters(SUMMARIES, { query: '小游戏', tag: null }).map((c) => c.name)).toEqual([
      '黑杰克',
    ]);
  });

  it('combines a tag filter with the search query', () => {
    expect(filterCharacters(SUMMARIES, { query: '', tag: '古风' }).map((c) => c.name)).toEqual([
      'Alice',
    ]);
    expect(filterCharacters(SUMMARIES, { query: '黑杰克', tag: '古风' })).toEqual([]);
    expect(filterCharacters(SUMMARIES, { query: '  ', tag: null })).toHaveLength(2);
  });
});

describe('character draft helpers', () => {
  it('parses comma, Chinese punctuation and newline separated tags without duplicates', () => {
    expect(parseTagList('古风, 剧情，古风、新标签\n 新标签 ,, ')).toEqual([
      '古风',
      '剧情',
      '新标签',
    ]);
  });

  it('maps a full card to an editable draft and back to a trimmed update', () => {
    const draft = { ...toCharacterDraft(FULL_CARD), name: '  黑杰克  ' };
    expect(draft.tagsText).toBe('验收夹具，小游戏');
    expect(draft.alternate_greetings).toEqual([]);
    const update = characterDraftToUpdate({
      ...draft,
      description: '改过的描述',
      alternate_greetings: ['备选一', '   ', '备选二'],
      system_prompt: '保持荷官口吻',
      tagsText: '验收夹具、小游戏',
    });
    expect(update).toEqual({
      name: '黑杰克',
      description: '改过的描述',
      personality: '沉稳',
      scenario: '牌桌',
      first_mes: '欢迎光临',
      alternate_greetings: ['备选一', '备选二'],
      system_prompt: '保持荷官口吻',
      creator_notes: '午夜的荷官',
      tags: ['验收夹具', '小游戏'],
    });
  });

  it('describes API, generic and unknown failures', () => {
    expect(describeError(new ApiError(404, 'not_found', '角色不存在'))).toBe('角色不存在');
    expect(describeError(new Error('解析失败'))).toBe('解析失败');
    expect(describeError('boom')).toBe('操作失败，请稍后再试');
  });
});
