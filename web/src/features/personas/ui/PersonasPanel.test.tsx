import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { getSettings, listPersonas, patchSettings } from '../api';
import type { PersonaSummary, SettingsResponse } from '../types';
import { PersonasPanel } from './PersonasPanel';

vi.mock('../api', () => ({
  listPersonas: vi.fn(),
  getSettings: vi.fn(),
  patchSettings: vi.fn(),
}));

const listPersonasMock = vi.mocked(listPersonas);
const getSettingsMock = vi.mocked(getSettings);
const patchSettingsMock = vi.mocked(patchSettings);

const personas: PersonaSummary[] = [
  { avatar: 'alice.png', name: 'alice' },
  { avatar: 'Bob Smith.png', name: 'Bob Smith' },
];

const baseSillytavern = {
  name1: 'Alice',
  username: 'Alice',
  user_avatar: 'alice.png',
  power_user: {
    persona_description: 'Tall traveler',
    persona_description_position: 0,
    personas: { 'alice.png': 'Alice', 'Bob Smith.png': 'Bob' },
    persona_descriptions: {
      'alice.png': { description: 'Tall traveler', position: 0, depth: 4 },
      'Bob Smith.png': { description: 'Short baker', position: 2, depth: 6 },
    },
  },
};

function makeSettings(sillytavern: Record<string, unknown>): SettingsResponse {
  return {
    rusttavern: {},
    revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
    sillytavern,
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  listPersonasMock.mockResolvedValue(personas);
  getSettingsMock.mockResolvedValue(makeSettings(baseSillytavern));
});

describe('PersonasPanel', () => {
  it('lists personas with encoded avatar URLs, current name and description', async () => {
    render(<PersonasPanel />);
    expect(await screen.findByRole('heading', { name: 'Alice' })).toBeInTheDocument();
    expect(screen.getByLabelText(/人设描述/)).toHaveValue('Tall traveler');

    const bobButton = screen.getByRole('button', { name: '选择人设 Bob' });
    expect(bobButton).toHaveAttribute('aria-pressed', 'false');
    const bobImg = bobButton.querySelector('img');
    expect(bobImg).toHaveAttribute('src', '/User Avatars/Bob%20Smith.png');

    const aliceButton = screen.getByRole('button', { name: '选择人设 Alice' });
    expect(aliceButton).toHaveAttribute('aria-pressed', 'true');
    expect(aliceButton).toBeDisabled();
    expect(screen.getByRole('button', { name: '保存描述' })).toBeDisabled();
  });

  it('switches the active persona through PATCH settings', async () => {
    const switched = {
      ...baseSillytavern,
      name1: 'Bob',
      username: 'Bob',
      user_avatar: 'Bob Smith.png',
      power_user: {
        ...baseSillytavern.power_user,
        persona_description: 'Short baker',
        persona_description_position: 2,
        persona_description_depth: 6,
      },
    };
    patchSettingsMock.mockResolvedValue(makeSettings(switched));

    render(<PersonasPanel />);
    const bobButton = await screen.findByRole('button', { name: '选择人设 Bob' });
    fireEvent.click(bobButton);

    await waitFor(() => expect(patchSettingsMock).toHaveBeenCalledTimes(1));
    expect(patchSettingsMock).toHaveBeenCalledWith({
      user_avatar: 'Bob Smith.png',
      name1: 'Bob',
      username: 'Bob',
      power_user: {
        persona_description: 'Short baker',
        persona_description_position: 2,
        persona_description_depth: 6,
      },
    });

    expect(await screen.findByRole('heading', { name: 'Bob' })).toBeInTheDocument();
    expect(screen.getByLabelText(/人设描述/)).toHaveValue('Short baker');
    expect(screen.getByRole('button', { name: '选择人设 Bob' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('saves an edited persona description via PATCH settings', async () => {
    const updated = {
      ...baseSillytavern,
      power_user: {
        ...baseSillytavern.power_user,
        persona_description: 'New description',
        persona_descriptions: {
          ...baseSillytavern.power_user.persona_descriptions,
          'alice.png': { description: 'New description', position: 0, depth: 4 },
        },
      },
    };
    patchSettingsMock.mockResolvedValue(makeSettings(updated));

    render(<PersonasPanel />);
    const textarea = await screen.findByLabelText(/人设描述/);
    const form = textarea.closest('form');
    expect(form).not.toBeNull();

    fireEvent.change(textarea, { target: { value: 'New description' } });
    const saveButton = within(form!).getByRole('button', { name: '保存描述' });
    expect(saveButton).toBeEnabled();
    fireEvent.click(saveButton);

    await waitFor(() => expect(patchSettingsMock).toHaveBeenCalledTimes(1));
    expect(patchSettingsMock).toHaveBeenCalledWith({
      power_user: {
        persona_description: 'New description',
        persona_descriptions: { 'alice.png': { description: 'New description' } },
      },
    });
    await waitFor(() => expect(saveButton).toBeDisabled());
  });

  it('shows an error and retries loading', async () => {
    listPersonasMock.mockRejectedValueOnce(new Error('personas unavailable'));
    listPersonasMock.mockResolvedValueOnce(personas);
    render(<PersonasPanel />);
    expect(await screen.findByRole('alert')).toHaveTextContent('读取人设失败：personas unavailable');
    fireEvent.click(screen.getByRole('button', { name: '重试' }));
    expect(await screen.findByRole('button', { name: '选择人设 Bob' })).toBeInTheDocument();
    expect(listPersonasMock).toHaveBeenCalledTimes(2);
  });
});
