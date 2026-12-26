import { useRef, useState, type FormEvent } from 'react';
import { Play } from 'lucide-react';
import { Button, GlassCard, Pill } from '@/shared/ui';
import { applyRegex } from '../api';
import {
  errorMessage,
  type RegexApplyResponse,
  type RegexPlacement,
  type RegexTarget,
} from '../types';
import { RegexRuns } from './RegexRuns';

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';
const LABEL = 'mb-1 block text-xs font-medium text-fg-muted';

const PLACEMENT_OPTIONS: readonly { value: RegexPlacement; label: string }[] = [
  { value: 'ai_output', label: 'AI 输出（ai_output）' },
  { value: 'user_input', label: '用户输入（user_input）' },
  { value: 'slash_command', label: '斜杠命令（slash_command）' },
  { value: 'world_info', label: '世界信息（world_info）' },
  { value: 'reasoning', label: '思维链（reasoning）' },
];

const TARGET_OPTIONS: readonly { value: RegexTarget; label: string }[] = [
  { value: 'display', label: '显示（display）' },
  { value: 'prompt', label: '提示词（prompt）' },
  { value: 'edit', label: '编辑（edit）' },
];

/** Calls the Rust regex engine; no pattern is ever compiled or executed in the browser. */
export function RegexTestBench() {
  const [text, setText] = useState('Hello world');
  const [placement, setPlacement] = useState<RegexPlacement>('ai_output');
  const [target, setTarget] = useState<RegexTarget>('display');
  const [rawDepth, setRawDepth] = useState('');
  const [streaming, setStreaming] = useState(false);
  const [result, setResult] = useState<RegexApplyResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const requestId = useRef(0);

  async function handleRun(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending) return;
    const depthText = rawDepth.trim();
    let depth: number | undefined;
    if (depthText !== '') {
      const parsed = Number(depthText);
      if (!Number.isInteger(parsed) || parsed < 0) {
        setError('深度必须是非负整数，留空表示不设深度窗口。');
        return;
      }
      depth = parsed;
    }
    const id = ++requestId.current;
    setPending(true);
    setError(null);
    try {
      const response = await applyRegex({
        text,
        placement,
        target,
        streaming,
        ...(depth !== undefined ? { depth } : {}),
      });
      if (requestId.current === id) setResult(response);
    } catch (cause) {
      if (requestId.current === id) {
        setResult(null);
        setError(errorMessage(cause));
      }
    } finally {
      if (requestId.current === id) setPending(false);
    }
  }

  return (
    <GlassCard className="space-y-4 p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 id="regex-bench-heading" className="text-sm font-semibold text-fg">
            实时调试台
          </h2>
          <p className="mt-0.5 text-xs text-fg-muted">
            发送到 <code className="font-mono">POST /api/v1/regex/apply</code>；规则在 Rust 后端执行，浏览器不运行正则。
          </p>
        </div>
        <Pill tone="accent" size="xs">
          后端执行
        </Pill>
      </div>

      <form onSubmit={(event) => void handleRun(event)} className="space-y-3">
        <div>
          <label htmlFor="regex-test-text" className={LABEL}>
            测试文本
          </label>
          <textarea
            id="regex-test-text"
            rows={3}
            value={text}
            onChange={(event) => setText(event.target.value)}
            className={FIELD}
            placeholder="输入一段文本…"
          />
        </div>
        <div className="grid gap-3 sm:grid-cols-3">
          <div>
            <label htmlFor="regex-placement" className={LABEL}>
              来源位置（placement）
            </label>
            <select
              id="regex-placement"
              value={placement}
              onChange={(event) => setPlacement(event.target.value as RegexPlacement)}
              className={FIELD}
            >
              {PLACEMENT_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label htmlFor="regex-target" className={LABEL}>
              目标（target）
            </label>
            <select
              id="regex-target"
              value={target}
              onChange={(event) => setTarget(event.target.value as RegexTarget)}
              className={FIELD}
            >
              {TARGET_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label htmlFor="regex-depth" className={LABEL}>
              深度（depth，可选）
            </label>
            <input
              id="regex-depth"
              type="number"
              min={0}
              step={1}
              inputMode="numeric"
              value={rawDepth}
              onChange={(event) => setRawDepth(event.target.value)}
              className={FIELD}
              placeholder="不限制"
            />
          </div>
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <label className="inline-flex items-center gap-2 text-sm text-fg-muted">
            <input
              type="checkbox"
              checked={streaming}
              onChange={(event) => setStreaming(event.target.checked)}
              className="size-4 accent-accent"
            />
            流式输出中（streaming）
          </label>
          <Button type="submit" size="sm" pending={pending}>
            <Play size={15} aria-hidden="true" />
            {pending ? '运行中…' : '运行测试'}
          </Button>
        </div>
      </form>

      {error ? (
        <p role="alert" className="rounded-xl border border-danger/30 bg-danger-soft px-3 py-2 text-xs text-danger">
          {error}
        </p>
      ) : null}

      {result ? (
        <section aria-label="测试结果" className="space-y-3 border-t border-line pt-3">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="text-sm font-semibold text-fg">转换结果</h3>
            <Pill tone={result.changed ? 'success' : 'neutral'} size="xs">
              {result.changed ? '文本已改变' : '文本未改变'}
            </Pill>
            {result.malformed > 0 ? (
              <Pill tone="warning" size="xs">
                跳过 {result.malformed} 条损坏规则
              </Pill>
            ) : null}
          </div>
          <pre
            aria-label="转换结果"
            className="max-h-56 overflow-auto rounded-xl border border-line bg-black/30 p-3 font-mono text-xs break-words whitespace-pre-wrap text-fg"
          >
            {result.text}
          </pre>
          <p className="text-xs text-fg-muted">
            规则来源：全局 {result.sources.global} · 预设 {result.sources.preset} · 角色 {result.sources.character}
          </p>
          <RegexRuns runs={result.runs} />
        </section>
      ) : null}
    </GlassCard>
  );
}
