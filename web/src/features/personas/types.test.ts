import { describe, expect, it } from 'vitest';
import {
  avatarUrl,
  buildDescriptionPatch,
  buildPersonaSwitchPatch,
  displayNameFor,
  displayUserName,
  parsePersonaSnapshot,
  type PersonaSnapshot,
} from './types';

const sillytavern = {
  name1: 'Alice',
  username: 'Legacy',
  user_avatar: 'alice.png',
  power_user: {
    persona_description: 'Tall traveler',
    personas: { 'alice.png': 'Alice', 'bob.png': 'Bob', broken: 42 },
    persona_descriptions: {
      'alice.png': { description: 'Tall traveler', position: 0, depth: 4, role: 1, lorebook: 'book' },
      'bob.png': { description: 'Short baker', position: 2 },
      'bad.png': 'not-a-descriptor',
    },
  },
};

describe('persona snapshot parsing', () => {
  it('reads name1, avatar, description and per-avatar maps', () => {
    const snapshot = parsePersonaSnapshot(sillytavern);
    expect(snapshot).toEqual({
      activeAvatar: 'alice.png',
      userName: 'Alice',
      description: 'Tall traveler',
      personas: { 'alice.png': 'Alice', 'bob.png': 'Bob' },
      descriptors: {
        'alice.png': {
          description: 'Tall traveler',
          position: 0,
          depth: 4,
          role: 1,
          lorebook: 'book',
        },
        'bob.png': { description: 'Short baker', position: 2 },
      },
    });
  });

  it('falls back to username and the legacy top-level description', () => {
    const snapshot = parsePersonaSnapshot({
      username: 'Legacy',
      persona_description: 'Old description',
    });
    expect(snapshot.userName).toBe('Legacy');
    expect(snapshot.description).toBe('Old description');
    expect(snapshot.activeAvatar).toBe('');
    expect(parsePersonaSnapshot({})).toEqual({
      activeAvatar: '',
      userName: '',
      description: '',
      personas: {},
      descriptors: {},
    });
  });
});

describe('persona patches and labels', () => {
  it('builds a switch patch with the persona name and descriptor fields', () => {
    expect(buildPersonaSwitchPatch(sillytavern, 'bob.png')).toEqual({
      user_avatar: 'bob.png',
      name1: 'Bob',
      username: 'Bob',
      power_user: {
        persona_description: 'Short baker',
        persona_description_position: 2,
      },
    });
  });

  it('does not override the user name when the persona has no stored name', () => {
    expect(buildPersonaSwitchPatch(sillytavern, 'unknown.png')).toEqual({
      user_avatar: 'unknown.png',
      power_user: { persona_description: '' },
    });
  });

  it('updates both the active description and the avatar descriptor', () => {
    expect(buildDescriptionPatch('alice.png', 'New bio')).toEqual({
      power_user: {
        persona_description: 'New bio',
        persona_descriptions: { 'alice.png': { description: 'New bio' } },
      },
    });
    expect(buildDescriptionPatch('', 'New bio')).toEqual({
      power_user: { persona_description: 'New bio' },
    });
  });

  it('formats avatar URLs and display names', () => {
    expect(avatarUrl('Bob Smith.png')).toBe('/User Avatars/Bob%20Smith.png');
    const snapshot: PersonaSnapshot = parsePersonaSnapshot(sillytavern);
    expect(displayUserName(snapshot)).toBe('Alice');
    expect(displayNameFor(snapshot, { avatar: 'bob.png', name: 'bob' })).toBe('Bob');
    expect(displayNameFor(snapshot, { avatar: 'carol.png', name: 'carol' })).toBe('carol');
    expect(displayNameFor(snapshot, { avatar: 'blank.png', name: '' })).toBe('未命名');
    expect(displayUserName(parsePersonaSnapshot({}))).toBe('User');
  });
});
