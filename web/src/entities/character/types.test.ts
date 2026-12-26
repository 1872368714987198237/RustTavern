import { describe, expect, it } from 'vitest';
import {
  characterAvatarUrl,
  characterHue,
  characterMonogram,
  characterSubtitle,
} from './types';

describe('character entity helpers', () => {
  it('builds an encoded avatar URL and treats blank avatars as missing', () => {
    expect(characterAvatarUrl('黑杰克.png')).toBe(
      `/characters/${encodeURIComponent('黑杰克.png')}`,
    );
    expect(characterAvatarUrl('   ')).toBeNull();
    expect(characterAvatarUrl(undefined)).toBeNull();
  });

  it('derives a stable 0–359 hue from the name', () => {
    const hue = characterHue('黑杰克');
    expect(hue).toBeGreaterThanOrEqual(0);
    expect(hue).toBeLessThan(360);
    expect(characterHue('黑杰克')).toBe(hue);
  });

  it('uses the first code point as the monogram', () => {
    expect(characterMonogram('黑杰克')).toBe('黑');
    expect(characterMonogram('alice')).toBe('A');
    expect(characterMonogram('  ')).toBe('?');
  });

  it('prefers creator notes, then creator, then a placeholder for subtitles', () => {
    expect(characterSubtitle({ creator_notes: '  荷官  ', creator: 'RustTavern' })).toBe('荷官');
    expect(characterSubtitle({ creator_notes: '', creator: 'RustTavern' })).toBe('RustTavern');
    expect(characterSubtitle({})).toBe('尚未填写角色介绍');
  });
});
