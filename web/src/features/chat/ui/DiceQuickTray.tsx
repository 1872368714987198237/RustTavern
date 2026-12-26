import { useState, type FormEvent } from 'react';
import { Dices } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { Button, Pill } from '@/shared/ui';
import type { DiceRollRequest, DiceRollView } from '../lib/interactiveTypes';
import { DiceRollCard } from './DiceRollCard';

export interface DiceQuickTrayProps {
  onRoll: (request: DiceRollRequest) => Promise<DiceRollView>;
  recentRolls?: readonly DiceRollView[];
  maxRecent?: number;
  className?: string;
}

const QUICK_FORMULAS: readonly { label: string; formula: string }[] = [
  { label: 'd4', formula: '1d4' },
  { label: 'd6', formula: '1d6' },
  { label: 'd8', formula: '1d8' },
  { label: 'd10', formula: '1d10' },
  { label: 'd12', formula: '1d12' },
  { label: 'd20', formula: '1d20' },
  { label: 'd100', formula: '1d100' },
  { label: '优势 2d20kh1', formula: '2d20kh1' },
  { label: '劣势 2d20kl1', formula: '2d20kl1' },
];

function parseOptionalInt(raw: string): { value?: number; invalid?: boolean } {
  const trimmed = raw.trim();
  if (!trimmed) return {};
  if (!/^-?\d+$/.test(trimmed)) return { invalid: true };
  return { value: Number(trimmed) };
}

/** 🎲 骰子盘 tab: quick dice, custom formula, DC/COC targets, recent rolls. */
export function DiceQuickTray({ onRoll, recentRolls, maxRecent = 5, className }: DiceQuickTrayProps) {
  const [formula, setFormula] = useState('1d20');
  const [label, setLabel] = useState('');
  const [dc, setDc] = useState('');
  const [targetUnder, setTargetUnder] = useState('');
  const [recordEvent, setRecordEvent] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [recent, setRecent] = useState<DiceRollView[]>(() => [...(recentRolls ?? [])]);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const trimmed = formula.trim();
    if (!trimmed) {
      setError('请输入骰子公式');
      return;
    }
    const dcParsed = parseOptionalInt(dc);
    const targetParsed = parseOptionalInt(targetUnder);
    if (dcParsed.invalid || targetParsed.invalid) {
      setError('DC / COC 目标值必须是整数');
      return;
    }
    const request: DiceRollRequest = { formula: trimmed, record_event: recordEvent };
    if (label.trim()) request.label = label.trim();
    if (dcParsed.value !== undefined) request.dc = dcParsed.value;
    if (targetParsed.value !== undefined) request.target_under = targetParsed.value;

    setPending(true);
    setError(null);
    try {
      const result = await onRoll(request);
      setRecent((previous) => [result, ...previous].slice(0, maxRecent));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : '掷骰失败');
    } finally {
      setPending(false);
    }
  }

  return (
    <form onSubmit={(event) => void handleSubmit(event)} className={cn('space-y-3', className)}>
      <section aria-label="快捷骰子" className="space-y-1.5">
        <h3 className="text-xs font-medium text-fg-muted">快捷骰子</h3>
        <div className="flex flex-wrap gap-1.5">
          {QUICK_FORMULAS.map((item) => (
            <button
              key={item.label}
              type="button"
              onClick={() => setFormula(item.formula)}
              className={cn(
                'min-h-9 rounded-full border px-3 text-xs font-medium transition-colors duration-150',
                formula === item.formula
                  ? 'border-accent/60 bg-accent-soft text-fg shadow-[0_0_12px_rgba(124,92,255,0.2)]'
                  : 'border-line bg-white/5 text-fg-muted hover:bg-white/10 hover:text-fg',
              )}
            >
              {item.label}
            </button>
          ))}
        </div>
      </section>

      <div className="grid gap-2 sm:grid-cols-2">
        <label className="flex flex-col gap-1 text-xs text-fg-muted">
          骰子公式
          <input
            aria-label="骰子公式"
            value={formula}
            onChange={(event) => setFormula(event.target.value)}
            placeholder="如 2d6+3、2d20kh1+5"
            className="h-10 rounded-xl border border-line bg-black/30 px-3 font-mono text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent"
          />
        </label>
        <label className="flex flex-col gap-1 text-xs text-fg-muted">
          检定标签
          <input
            aria-label="检定标签"
            value={label}
            onChange={(event) => setLabel(event.target.value)}
            placeholder="如 力量检定（可选）"
            className="h-10 rounded-xl border border-line bg-black/30 px-3 text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent"
          />
        </label>
      </div>

      <div className="grid grid-cols-2 gap-2">
        <label className="flex flex-col gap-1 text-xs text-fg-muted">
          DC 难度
          <input
            aria-label="DC 难度"
            type="number"
            inputMode="numeric"
            value={dc}
            onChange={(event) => setDc(event.target.value)}
            placeholder="可选"
            className="h-10 rounded-xl border border-line bg-black/30 px-3 font-mono text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent"
          />
        </label>
        <label className="flex flex-col gap-1 text-xs text-fg-muted">
          COC 目标值
          <input
            aria-label="COC 目标值"
            type="number"
            inputMode="numeric"
            value={targetUnder}
            onChange={(event) => setTargetUnder(event.target.value)}
            placeholder="可选（掷骰 ≤ 目标）"
            className="h-10 rounded-xl border border-line bg-black/30 px-3 font-mono text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent"
          />
        </label>
      </div>

      <label className="flex min-h-9 items-center gap-2 text-xs text-fg-muted">
        <input
          type="checkbox"
          checked={recordEvent}
          onChange={(event) => setRecordEvent(event.target.checked)}
          className="size-4 accent-[var(--color-accent)]"
        />
        记入互动事件
      </label>

      {error ? (
        <p role="alert" className="text-xs text-danger">
          {error}
        </p>
      ) : null}

      <Button type="submit" size="sm" pending={pending} className="w-full">
        <Dices size={15} aria-hidden="true" />
        掷骰
      </Button>

      <section aria-label="最近掷骰" className="space-y-2">
        <div className="flex items-center justify-between gap-2">
          <h3 className="text-xs font-medium text-fg-muted">最近掷骰</h3>
          {recent.length > 0 ? <Pill size="xs">{recent.length} 次</Pill> : null}
        </div>
        {recent.length === 0 ? (
          <p className="rounded-xl border border-dashed border-line px-3 py-5 text-center text-xs text-fg-faint">
            还没有掷骰记录。
          </p>
        ) : (
          <div className="space-y-2">
            {recent.map((roll, index) => (
              <DiceRollCard key={`${roll.formula}-${roll.total}-${index}`} roll={roll} compact />
            ))}
          </div>
        )}
      </section>
    </form>
  );
}
