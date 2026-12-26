import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useToastStore } from '@/shared/model/uiStore';
import { createGroup, deleteGroup, listGroups, updateGroup } from '../api';
import type { GroupCharacterOption, GroupWithDescription } from '../types';
import { GroupsPanel } from './GroupsPanel';

vi.mock('../api', () => ({
  listGroups: vi.fn(),
  createGroup: vi.fn(),
  updateGroup: vi.fn(),
  deleteGroup: vi.fn(),
}));

const mockedListGroups = vi.mocked(listGroups);
const mockedCreateGroup = vi.mocked(createGroup);
const mockedUpdateGroup = vi.mocked(updateGroup);
const mockedDeleteGroup = vi.mocked(deleteGroup);

const CHARACTERS: GroupCharacterOption[] = [
  { avatar: 'alice.png', name: '爱丽丝' },
  { avatar: 'bob.png', name: '鲍勃' },
  { avatar: 'cara.png', name: '卡拉' },
];

function makeGroup(overrides: Partial<GroupWithDescription> = {}): GroupWithDescription {
  return {
    id: 'g1',
    name: '茶话会',
    members: ['alice.png', 'bob.png'],
    avatar_url: null,
    allow_self_responses: false,
    activation_strategy: 0,
    generation_mode: 0,
    disabled_members: [],
    chat_metadata: {},
    fav: false,
    chat_id: 'chat-1',
    chats: [],
    auto_mode_delay: 5,
    generation_mode_join_prefix: '',
    generation_mode_join_suffix: '',
    hideMutedSprites: false,
    past_metadata: {},
    ...overrides,
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  useToastStore.setState({ toasts: [] });
  mockedListGroups.mockResolvedValue([makeGroup()]);
  mockedDeleteGroup.mockResolvedValue({ id: 'g1' });
});

describe('GroupsPanel', () => {
  it('lists groups with member pills, strategy labels and enters a group', async () => {
    mockedListGroups.mockResolvedValue([
      makeGroup({ id: 'g1', name: '茶话会', activation_strategy: 0, members: ['alice.png', 'bob.png', 'ghost.png'] }),
      makeGroup({ id: 'g2', name: '小队', activation_strategy: 1, members: ['cara.png'] }),
      makeGroup({ id: 'g3', name: '随机房', activation_strategy: 2, members: ['cara.png'] }),
      makeGroup({ id: 'g4', name: '接力', activation_strategy: 3, members: ['cara.png'] }),
    ]);
    const onEnterGroup = vi.fn();
    render(<GroupsPanel availableCharacters={CHARACTERS} onEnterGroup={onEnterGroup} />);

    expect(await screen.findByText('茶话会')).toBeInTheDocument();
    expect(screen.getByText('自然轮流')).toBeInTheDocument();
    expect(screen.getByText('手动点名')).toBeInTheDocument();
    expect(screen.getByText('池化随机')).toBeInTheDocument();
    expect(screen.getByText('按顺序')).toBeInTheDocument();
    expect(screen.getByText('爱丽丝')).toBeInTheDocument();
    expect(screen.getByText('鲍勃')).toBeInTheDocument();
    expect(screen.getByText('ghost.png')).toBeInTheDocument();
    expect(screen.getByText('3 位成员')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '进入群聊 茶话会' }));
    expect(onEnterGroup).toHaveBeenCalledWith(expect.objectContaining({ id: 'g1', name: '茶话会' }));
  });

  it('creates a group with ordered members, strategy and self-response toggle', async () => {
    mockedListGroups.mockResolvedValue([]);
    mockedCreateGroup.mockResolvedValue(
      makeGroup({
        id: 'g-new',
        name: '新群聊',
        description: '一起冒险',
        members: ['bob.png', 'alice.png'],
        activation_strategy: 2,
        allow_self_responses: true,
      }),
    );
    render(<GroupsPanel availableCharacters={CHARACTERS} />);
    expect(await screen.findByText('还没有群聊')).toBeInTheDocument();

    fireEvent.click(screen.getAllByRole('button', { name: '新建群聊' })[0]!);
    const dialog = await screen.findByRole('dialog', { name: '新建群聊' });
    const save = within(dialog).getByRole('button', { name: '创建群聊' });
    expect(save).toBeDisabled();

    fireEvent.change(within(dialog).getByLabelText('群聊名称'), { target: { value: ' 新群聊 ' } });
    fireEvent.change(within(dialog).getByLabelText('群聊描述'), { target: { value: '一起冒险' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '添加 爱丽丝' }));
    expect(save).toBeDisabled();
    expect(within(dialog).getByRole('button', { name: '上移 爱丽丝' })).toBeDisabled();

    fireEvent.click(within(dialog).getByRole('button', { name: '添加 鲍勃' }));
    expect(save).toBeEnabled();
    fireEvent.click(within(dialog).getByRole('button', { name: '上移 鲍勃' }));
    expect(within(dialog).getByRole('button', { name: '上移 鲍勃' })).toBeDisabled();
    expect(within(dialog).getByRole('button', { name: '下移 鲍勃' })).toBeEnabled();

    fireEvent.click(within(dialog).getByRole('radio', { name: /池化随机/ }));
    expect(within(dialog).getByRole('radio', { name: /池化随机/ })).toBeChecked();
    const selfToggle = within(dialog).getByRole('switch', { name: /允许连续自我回应/ });
    expect(selfToggle).toHaveAttribute('aria-checked', 'false');
    fireEvent.click(selfToggle);
    expect(selfToggle).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(save);
    await waitFor(() =>
      expect(mockedCreateGroup).toHaveBeenCalledWith({
        name: '新群聊',
        description: '一起冒险',
        members: ['bob.png', 'alice.png'],
        activation_strategy: 2,
        allow_self_responses: true,
      }),
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(await screen.findByText('新群聊')).toBeInTheDocument();
    expect(screen.getByText('一起冒险')).toBeInTheDocument();
    expect(screen.getByText('池化随机')).toBeInTheDocument();
    expect(useToastStore.getState().toasts.some((item) => item.title === '群聊已创建')).toBe(true);
  });

  it('keeps the editor open and shows save errors', async () => {
    mockedListGroups.mockResolvedValue([]);
    mockedCreateGroup.mockRejectedValueOnce(new Error('名称重复'));
    render(<GroupsPanel availableCharacters={CHARACTERS} />);
    await screen.findByText('还没有群聊');

    fireEvent.click(screen.getAllByRole('button', { name: '新建群聊' })[0]!);
    const dialog = await screen.findByRole('dialog', { name: '新建群聊' });
    fireEvent.change(within(dialog).getByLabelText('群聊名称'), { target: { value: '重复群' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '添加 爱丽丝' }));
    fireEvent.click(within(dialog).getByRole('button', { name: '添加 鲍勃' }));
    fireEvent.click(within(dialog).getByRole('button', { name: '创建群聊' }));

    const alert = await within(dialog).findByRole('alert');
    expect(alert).toHaveTextContent('名称重复');
    expect(screen.getByRole('dialog', { name: '新建群聊' })).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: '创建群聊' })).toBeEnabled();
  });

  it('edits an existing group, preserves payload fields and reorders members', async () => {
    const existing = makeGroup({
      id: 'g1',
      name: '茶话会',
      description: '闲聊',
      members: ['alice.png', 'bob.png'],
      activation_strategy: 1,
      allow_self_responses: true,
    });
    mockedListGroups.mockResolvedValue([existing]);
    mockedUpdateGroup.mockResolvedValue({
      ...existing,
      name: '新茶话会',
      members: ['bob.png', 'cara.png'],
      activation_strategy: 0,
      allow_self_responses: false,
    });
    render(<GroupsPanel availableCharacters={CHARACTERS} />);
    await screen.findByText('茶话会');
    fireEvent.click(screen.getByRole('button', { name: '编辑 茶话会' }));

    const dialog = await screen.findByRole('dialog', { name: '编辑群聊' });
    expect(within(dialog).getByLabelText('群聊名称')).toHaveValue('茶话会');
    expect(within(dialog).getByLabelText('群聊描述')).toHaveValue('闲聊');
    expect(within(dialog).getByRole('radio', { name: /手动点名/ })).toBeChecked();
    expect(within(dialog).getByRole('switch', { name: /允许连续自我回应/ })).toHaveAttribute(
      'aria-checked',
      'true',
    );

    fireEvent.change(within(dialog).getByLabelText('群聊名称'), {
      target: { value: '新茶话会' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '移除 爱丽丝' }));
    expect(within(dialog).getByRole('button', { name: '保存修改' })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole('button', { name: '添加 卡拉' }));
    fireEvent.click(within(dialog).getByRole('radio', { name: /自然轮流/ }));
    fireEvent.click(within(dialog).getByRole('switch', { name: /允许连续自我回应/ }));
    fireEvent.click(within(dialog).getByRole('button', { name: '保存修改' }));

    await waitFor(() =>
      expect(mockedUpdateGroup).toHaveBeenCalledWith(
        'g1',
        expect.objectContaining({
          id: 'g1',
          name: '新茶话会',
          description: '闲聊',
          members: ['bob.png', 'cara.png'],
          activation_strategy: 0,
          allow_self_responses: false,
        }),
      ),
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(await screen.findByText('新茶话会')).toBeInTheDocument();
    expect(screen.getByText('自然轮流')).toBeInTheDocument();
  });

  it('deletes a group and shows a toast', async () => {
    render(<GroupsPanel availableCharacters={CHARACTERS} />);
    await screen.findByText('茶话会');

    fireEvent.click(screen.getByRole('button', { name: '删除 茶话会' }));
    await waitFor(() => expect(mockedDeleteGroup).toHaveBeenCalledWith('g1'));
    await waitFor(() => expect(screen.queryByText('茶话会')).not.toBeInTheDocument());
    expect(useToastStore.getState().toasts.some((item) => item.title === '群聊已删除')).toBe(true);
  });

  it('shows load failures and retries', async () => {
    mockedListGroups.mockRejectedValueOnce(new Error('读取失败')).mockResolvedValueOnce([makeGroup()]);
    render(<GroupsPanel availableCharacters={CHARACTERS} />);

    expect(await screen.findByRole('alert')).toHaveTextContent('读取失败');
    fireEvent.click(screen.getByRole('button', { name: '重试' }));
    expect(await screen.findByText('茶话会')).toBeInTheDocument();
  });
});
