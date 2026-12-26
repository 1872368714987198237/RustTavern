import { useState } from 'react';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type {
  DiceRollRequest,
  DiceRollView,
  ExtensionToolSummary,
  InteractiveStateView,
  ReactionMode,
  ToolRunView,
  ToolToggleSettings,
  WidgetEventView,
} from '../lib/interactiveTypes';
import { DiceRollCard } from './DiceRollCard';
import { InteractiveSidePanel } from './InteractiveSidePanel';
import { ToolRunCard } from './ToolRunCard';
import { WidgetEventQueueBar } from './WidgetEventQueueBar';

function makeRoll(overrides: Partial<DiceRollView> = {}): DiceRollView {
  return {
    formula: '1d20',
    normalized: '1d20',
    label: null,
    secret: false,
    total: 10,
    terms: [
      {
        kind: 'dice',
        expression: '1d20',
        negative: false,
        rolls: [10],
        kept_indices: [0],
        subtotal: 10,
      },
    ],
    is_critical_success: false,
    is_critical_failure: false,
    dc: null,
    target_under: null,
    success: null,
    tier: null,
    summary: '1d20 → [10] = 10',
    ...overrides,
  };
}

const blackjackEvent: WidgetEventView = {
  id: 'evt-blackjack',
  source: 'statusbar',
  event: 'blackjack_round_settled',
  summary: '21点第1局：荷官赢，输 100 筹码',
  state_patch: { chips: 900, rounds: 1 },
  reaction: null,
  created_at: '2026-12-26T00:00:00.000Z',
  consumed: false,
};

const diceEvent: WidgetEventView = {
  id: 'evt-dice',
  source: 'dice_widget',
  event: 'dice_rolled',
  summary: '快捷骰 d20 掷出 18',
  reaction: 'queue',
  created_at: '2026-12-26T00:00:05.000Z',
  consumed: false,
};

describe('DiceRollCard', () => {
  it('highlights kept dice, strikes dropped dice and shows a passing DC pill', () => {
    const roll = makeRoll({
      formula: '2d20kh1',
      normalized: '2d20kh1',
      label: '力量检定',
      total: 18,
      terms: [
        {
          kind: 'dice',
          expression: '2d20kh1',
          negative: false,
          rolls: [18, 7],
          kept_indices: [0],
          subtotal: 18,
        },
      ],
      dc: 15,
      success: true,
      tier: '成功',
      summary: '力量检定：保留 18，DC 15 成功',
    });

    render(<DiceRollCard roll={roll} />);

    expect(screen.getByText('力量检定')).toBeInTheDocument();
    expect(screen.getAllByText('2d20kh1').length).toBeGreaterThanOrEqual(2);
    expect(screen.getByText('DC 15 成功')).toBeInTheDocument();
    const kept = screen.getByText('[18]');
    const dropped = screen.getByText('[7]');
    expect(kept).toHaveAttribute('data-kept', 'true');
    expect(kept).not.toHaveClass('line-through');
    expect(dropped).toHaveAttribute('data-kept', 'false');
    expect(dropped).toHaveClass('line-through');
  });

  it('glows gold for a NAT 20 crit and marks secret rolls', () => {
    const roll = makeRoll({
      formula: '1d20',
      normalized: '1d20',
      label: '命中检定',
      secret: true,
      total: 20,
      terms: [
        {
          kind: 'dice',
          expression: '1d20',
          negative: false,
          rolls: [20],
          kept_indices: [0],
          subtotal: 20,
        },
      ],
      is_critical_success: true,
      summary: '命中检定 → [20] = 20',
    });

    render(<DiceRollCard roll={roll} />);

    expect(screen.getByText('大成功')).toBeInTheDocument();
    expect(screen.getByText('NAT 20')).toBeInTheDocument();
    expect(screen.getByText('秘密')).toBeInTheDocument();
    const card = screen.getByTestId('dice-roll-card');
    expect(card).toHaveAttribute('data-critical', 'success');
    expect(card).toHaveClass('border-warning/50');
  });

  it('marks a NAT 1 fumble and a failed DC check', () => {
    const fumble = makeRoll({
      total: 1,
      terms: [
        {
          kind: 'dice',
          expression: '1d20',
          negative: false,
          rolls: [1],
          kept_indices: [0],
          subtotal: 1,
        },
      ],
      is_critical_failure: true,
      dc: 15,
      success: false,
      tier: '失败',
      summary: '1d20 → [1] = 1（DC 15 失败）',
    });
    render(<DiceRollCard roll={fumble} />);

    expect(screen.getByText('大失败')).toBeInTheDocument();
    expect(screen.getByText('NAT 1')).toBeInTheDocument();
    expect(screen.getByText('DC 15 失败')).toBeInTheDocument();
    const card = screen.getByTestId('dice-roll-card');
    expect(card).toHaveAttribute('data-critical', 'fumble');
    expect(card).toHaveClass('border-danger/50');
  });

  it('renders a COC roll-under tier pill', () => {
    const coc = makeRoll({
      formula: '1d100',
      normalized: '1d100',
      label: '侦查',
      total: 28,
      terms: [
        {
          kind: 'dice',
          expression: '1d100',
          negative: false,
          rolls: [28],
          kept_indices: [0],
          subtotal: 28,
        },
      ],
      target_under: 60,
      success: true,
      tier: '困难成功',
      summary: '侦查 1d100 → [28] = 28（目标 60 困难成功）',
    });
    render(<DiceRollCard roll={coc} />);

    expect(screen.getByText('目标 60 困难成功')).toBeInTheDocument();
  });
});

describe('ToolRunCard', () => {
  const pendingRun: ToolRunView = {
    call_id: 'call_pending',
    name: 'roll_dice',
    arguments: '{"formula":"1d20"}',
    ok: true,
    content: '',
    data: null,
    pending: true,
    delegated: false,
  };

  it('shows a running spinner and origin badge while pending', () => {
    const { rerender } = render(<ToolRunCard run={pendingRun} />);

    expect(screen.getByText('内置工具')).toBeInTheDocument();
    expect(screen.getByText('运行中…')).toBeInTheDocument();
    const card = screen.getByTestId('tool-run-card');
    expect(card).toHaveAttribute('aria-busy', 'true');
    expect(card).toHaveAttribute('data-pending', 'true');

    rerender(<ToolRunCard run={{ ...pendingRun, name: 'poker_bet', delegated: true }} />);
    expect(screen.getByText('扩展工具')).toBeInTheDocument();
    expect(screen.getByText('poker_bet')).toBeInTheDocument();
  });

  it('delegates dice tool results to DiceRollCard', () => {
    const roll = makeRoll({
      formula: '2d6+3',
      normalized: '2d6+3',
      label: '火球术伤害',
      total: 24,
      terms: [
        {
          kind: 'dice',
          expression: '2d6',
          negative: false,
          rolls: [6, 5],
          kept_indices: [0, 1],
          subtotal: 11,
        },
        {
          kind: 'constant',
          expression: '3',
          negative: false,
          rolls: [],
          kept_indices: [],
          subtotal: 3,
        },
      ],
      summary: '火球术伤害 2d6+3 → [6, 5] + 3 = 24',
    });
    const run: ToolRunView = {
      call_id: 'call_dice',
      name: 'roll_dice',
      arguments: '{"formula":"2d6+3"}',
      ok: true,
      content: roll.summary,
      data: roll,
      card_kind: 'dice',
    };

    render(<ToolRunCard run={run} />);

    expect(screen.getByTestId('dice-roll-card')).toBeInTheDocument();
    expect(screen.getByText('火球术伤害')).toBeInTheDocument();
    expect(screen.getByText('24')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /展开 roll_dice 详情/ })).not.toBeInTheDocument();
  });

  it('expands a custom Pi extension tool to inspect arguments and data', () => {
    const run: ToolRunView = {
      call_id: 'call_initiative',
      name: 'dnd_initiative',
      arguments: '{"bonus":2,"players":["Alice","Bob"]}',
      ok: true,
      content: '先攻顺序：Alice 18，Bob 12',
      data: { order: ['Alice', 'Bob'], round: 1 },
      delegated: true,
    };

    render(<ToolRunCard run={run} />);

    expect(screen.getByText('扩展工具')).toBeInTheDocument();
    expect(screen.getByText('先攻顺序：Alice 18，Bob 12')).toBeInTheDocument();
    const toggle = screen.getByRole('button', { name: '展开 dnd_initiative 详情' });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText('参数')).not.toBeInTheDocument();

    fireEvent.click(toggle);

    expect(screen.getByRole('button', { name: '收起 dnd_initiative 详情' })).toHaveAttribute(
      'aria-expanded',
      'true',
    );
    expect(screen.getByText('参数')).toBeInTheDocument();
    expect(screen.getByText('返回数据')).toBeInTheDocument();
    expect(screen.getByText('bonus:')).toBeInTheDocument();
    expect(screen.getByText('round:')).toBeInTheDocument();
    expect(screen.getAllByText('"Alice"').length).toBeGreaterThanOrEqual(1);
  });

  it('shows a failure badge and error text for a failed custom tool', () => {
    const run: ToolRunView = {
      call_id: 'call_fail',
      name: 'poker_bet',
      arguments: '{"amount":500}',
      ok: false,
      content: '筹码不足',
      data: null,
      delegated: true,
    };

    render(<ToolRunCard run={run} />);

    expect(screen.getByText('失败')).toBeInTheDocument();
    expect(screen.getByText('筹码不足')).toBeInTheDocument();
  });

  it('renders built-in state, recall and calc cards', () => {
    const { unmount } = render(
      <ToolRunCard
        run={{
          call_id: 'call_state',
          name: 'update_state',
          arguments: '{"patch":{"hp":7},"reason":"受到伤害"}',
          ok: true,
          content: '{"version":5}',
          data: { state: { hp: 7, gold: 3 }, version: 5, reaction_mode: 'queue' },
          card_kind: 'state',
        }}
      />,
    );
    expect(screen.getByText('v5')).toBeInTheDocument();
    expect(screen.getByText('受到伤害')).toBeInTheDocument();
    expect(screen.getByText('查看 JSON')).toBeInTheDocument();
    unmount();

    const { unmount: unmountRecall } = render(
      <ToolRunCard
        run={{
          call_id: 'call_recall',
          name: 'recall_chat',
          arguments: '{"query":"青铜龙"}',
          ok: true,
          content: '命中 1 条',
          data: [{ index: 2, author: 'Alice', is_user: false, score: 3.2, excerpt: '青铜龙在北方' }],
          card_kind: 'recall',
        }}
      />,
    );
    expect(screen.getByText('楼层 #3')).toBeInTheDocument();
    expect(screen.getByText('青铜龙在北方')).toBeInTheDocument();
    unmountRecall();

    render(
      <ToolRunCard
        run={{
          call_id: 'call_calc',
          name: 'calc',
          arguments: '{"expression":"2+3*4"}',
          ok: true,
          content: '14',
          data: { expression: '2+3*4', value: 14 },
          card_kind: 'calc',
        }}
      />,
    );
    expect(screen.getByText('2+3*4')).toBeInTheDocument();
    expect(screen.getByText('14')).toBeInTheDocument();
  });
});

function QueueHarness({
  initialEvents,
  initialMode,
  onTriggerReaction,
  onClearEvents,
  onChangeMode,
}: {
  initialEvents: WidgetEventView[];
  initialMode: ReactionMode;
  onTriggerReaction: () => void;
  onClearEvents: () => void;
  onChangeMode: (mode: ReactionMode) => void;
}) {
  const [events, setEvents] = useState(initialEvents);
  const [mode, setMode] = useState<ReactionMode>(initialMode);
  return (
    <WidgetEventQueueBar
      events={events}
      mode={mode}
      onTriggerReaction={onTriggerReaction}
      onClearEvents={() => {
        onClearEvents();
        setEvents([]);
      }}
      onChangeMode={(next) => {
        onChangeMode(next);
        setMode(next);
      }}
    />
  );
}

describe('WidgetEventQueueBar', () => {
  it('returns nothing when there are no pending events in queue mode', () => {
    const { container } = render(
      <WidgetEventQueueBar
        events={[]}
        mode="queue"
        onTriggerReaction={vi.fn()}
        onClearEvents={vi.fn()}
        onChangeMode={vi.fn()}
      />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it('lists queued events, triggers a reaction, switches to auto mode and clears the queue', () => {
    const onTriggerReaction = vi.fn();
    const onClearEvents = vi.fn();
    const onChangeMode = vi.fn();

    render(
      <QueueHarness
        initialEvents={[blackjackEvent, diceEvent]}
        initialMode="queue"
        onTriggerReaction={onTriggerReaction}
        onClearEvents={onClearEvents}
        onChangeMode={onChangeMode}
      />,
    );

    expect(screen.getByText('🃏 21点第1局：荷官赢，输 100 筹码')).toBeInTheDocument();
    expect(screen.getByText('🎲 快捷骰 d20 掷出 18')).toBeInTheDocument();
    expect(screen.getByText('2 条')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '队列回应' })).toHaveAttribute('aria-pressed', 'true');

    fireEvent.click(screen.getByRole('button', { name: '让 TA 回应' }));
    expect(onTriggerReaction).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: '自动接话' }));
    expect(onChangeMode).toHaveBeenCalledWith('auto');
    expect(screen.getByRole('button', { name: '自动接话' })).toHaveAttribute('aria-pressed', 'true');

    fireEvent.click(screen.getByRole('button', { name: '清空' }));
    expect(onClearEvents).toHaveBeenCalledTimes(1);
    expect(screen.queryByText(/21点第1局/)).not.toBeInTheDocument();
    expect(screen.getByText('当前回应模式：自动接话')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '队列回应' }));
    expect(onChangeMode).toHaveBeenLastCalledWith('queue');
    expect(screen.queryByRole('region', { name: '待回应互动事件' })).not.toBeInTheDocument();
  });
});

const rollResult: DiceRollView = makeRoll({
  formula: '2d20kh1+5',
  normalized: '2d20kh1+5',
  label: '力量检定',
  total: 23,
  terms: [
    {
      kind: 'dice',
      expression: '2d20kh1',
      negative: false,
      rolls: [18, 7],
      kept_indices: [0],
      subtotal: 18,
    },
    {
      kind: 'constant',
      expression: '5',
      negative: false,
      rolls: [],
      kept_indices: [],
      subtotal: 5,
    },
  ],
  dc: 15,
  success: true,
  tier: '成功',
  summary: '力量检定 2d20kh1+5 → [18, 7] 取 18 + 5 = 23（DC 15 成功）',
});

const stateFixture: InteractiveStateView = {
  state: { hp: 10, gold: 3 },
  version: 3,
  reaction_mode: 'queue',
  history: [
    {
      version: 1,
      reason: '战斗开始',
      source: 'widget',
      timestamp: '2026-12-26T00:00:00.000Z',
      state: { hp: 12, gold: 3 },
    },
    {
      version: 2,
      reason: '受到伤害',
      source: 'pi_tool',
      timestamp: '2026-12-26T00:01:00.000Z',
      state: { hp: 10, gold: 3 },
    },
  ],
  widget_events: [],
};

const initialTools: ToolToggleSettings = {
  enabled: true,
  builtin: {
    roll_dice: true,
    get_state: true,
    update_state: true,
    recall_chat: true,
    calc: true,
  },
};

const extensionSummaries: ExtensionToolSummary[] = [
  { id: 'blackjack', name: '黑杰克牌桌', enabled: true, tools: ['poker_bet', 'poker_stand'] },
  { id: 'disabled', name: '已停用扩展', enabled: false, tools: ['ignored_tool'] },
];

interface PanelHarnessProps {
  onRollDice: (request: DiceRollRequest) => Promise<DiceRollView>;
  onApplyStatePatch: (patch: Record<string, unknown>) => Promise<void> | void;
  onRollback: (version: number) => Promise<void> | void;
  onToggleTools: (next: ToolToggleSettings) => void;
}

function PanelHarness({ onRollDice, onApplyStatePatch, onRollback, onToggleTools }: PanelHarnessProps) {
  const [tools, setTools] = useState<ToolToggleSettings>(initialTools);
  return (
    <InteractiveSidePanel
      open
      onClose={() => undefined}
      state={stateFixture}
      tools={tools}
      extensions={extensionSummaries}
      onRollDice={onRollDice}
      onApplyStatePatch={onApplyStatePatch}
      onRollback={onRollback}
      onToggleTools={(next) => {
        onToggleTools(next);
        setTools(next);
      }}
    />
  );
}

describe('InteractiveSidePanel', () => {
  it('rolls 2d20kh1+5, switches to state tab and rolls back, then toggles built-in tools', async () => {
    const onRollDice = vi.fn(async (request: DiceRollRequest) => ({
      ...rollResult,
      formula: request.formula,
      normalized: request.formula,
    }));
    const onApplyStatePatch = vi.fn();
    const onRollback = vi.fn();
    const onToggleTools = vi.fn();

    render(
      <PanelHarness
        onRollDice={onRollDice}
        onApplyStatePatch={onApplyStatePatch}
        onRollback={onRollback}
        onToggleTools={onToggleTools}
      />,
    );

    expect(screen.getByRole('heading', { name: '互动面板' })).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: /骰子盘/ })).toHaveAttribute('aria-selected', 'true');

    fireEvent.click(screen.getByRole('button', { name: '优势 2d20kh1' }));
    expect(screen.getByLabelText('骰子公式')).toHaveValue('2d20kh1');
    fireEvent.change(screen.getByLabelText('骰子公式'), { target: { value: '2d20kh1+5' } });
    fireEvent.change(screen.getByLabelText('检定标签'), { target: { value: '力量检定' } });
    fireEvent.change(screen.getByLabelText('DC 难度'), { target: { value: '15' } });
    fireEvent.click(screen.getByRole('checkbox', { name: '记入互动事件' }));
    fireEvent.click(screen.getByRole('button', { name: '掷骰' }));

    await waitFor(() =>
      expect(onRollDice).toHaveBeenCalledWith({
        formula: '2d20kh1+5',
        label: '力量检定',
        dc: 15,
        record_event: true,
      }),
    );
    expect(await screen.findByRole('article', { name: '力量检定' })).toBeInTheDocument();
    expect(screen.getByText('[18]')).toHaveAttribute('data-kept', 'true');
    expect(screen.getByText('[7]')).toHaveAttribute('data-kept', 'false');
    expect(screen.getByText('DC 15 成功')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('tab', { name: /实时状态/ }));
    expect(screen.getByRole('tab', { name: /实时状态/ })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByText('hp')).toBeInTheDocument();
    expect(screen.getByText('10')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('状态 JSON 补丁'), { target: { value: '{"hp":7}' } });
    fireEvent.click(screen.getByRole('button', { name: '应用变更' }));
    await waitFor(() => expect(onApplyStatePatch).toHaveBeenCalledWith({ hp: 7 }));

    const rollbackButtons = screen.getAllByRole('button', { name: '回滚到此版本' });
    expect(rollbackButtons).toHaveLength(2);
    fireEvent.click(rollbackButtons[0]!);
    await waitFor(() => expect(onRollback).toHaveBeenCalledWith(2));
    expect(screen.getByText('受到伤害')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('tab', { name: /Pi 工具开关/ }));
    const master = screen.getByRole('switch', { name: '启用对话工具环' });
    expect(master).toHaveAttribute('aria-checked', 'true');
    const rollSwitch = screen.getByRole('switch', { name: '掷骰 roll_dice' });
    expect(rollSwitch).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(rollSwitch);
    expect(onToggleTools).toHaveBeenCalledTimes(1);
    expect(onToggleTools.mock.calls[0]?.[0]).toMatchObject({
      enabled: true,
      builtin: { roll_dice: false },
    });
    expect(screen.getByRole('switch', { name: '掷骰 roll_dice' })).toHaveAttribute(
      'aria-checked',
      'false',
    );

    expect(screen.getByText('黑杰克牌桌')).toBeInTheDocument();
    expect(screen.getByText('poker_bet')).toBeInTheDocument();
    expect(screen.queryByText('ignored_tool')).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: /扩展工坊/ })).toHaveAttribute('href', '#/studio');

    fireEvent.click(master);
    expect(screen.getByRole('switch', { name: '启用对话工具环' })).toHaveAttribute(
      'aria-checked',
      'false',
    );
  });
});
