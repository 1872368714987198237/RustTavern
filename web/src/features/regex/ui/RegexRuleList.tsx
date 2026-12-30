import { Regex } from 'lucide-react';
import { EmptyState, GlassCard, Pill, SwitchKnob } from '@/shared/ui';
import type { RegexRuleSummary } from '../types';

export interface RegexRuleListProps {
  rules: RegexRuleSummary[];
  pendingIndex: number | null;
  onToggle: (index: number, nextDisabled: boolean) => void;
}

function RuleBadges({ rule }: { rule: RegexRuleSummary }) {
  if (!rule.readable) return <Pill tone="danger" size="xs">条目损坏</Pill>;
  return (
    <>
      <Pill tone={rule.disabled ? 'neutral' : 'success'} size="xs">
        {rule.disabled ? '已停用' : '启用中'}
      </Pill>
      {rule.display ? (
        <Pill tone="accent" size="xs">
          显示
        </Pill>
      ) : null}
      {rule.prompt ? (
        <Pill tone="rose" size="xs">
          提示词
        </Pill>
      ) : null}
      {!rule.display && !rule.prompt ? (
        <Pill tone={rule.runOnEdit ? 'accent' : 'neutral'} size="xs">
          {rule.runOnEdit ? '编辑' : '未绑定目标'}
        </Pill>
      ) : null}
      <Pill tone={rule.stage === 'html' ? 'warning' : 'neutral'} size="xs">
        {rule.stage === 'html' ? 'HTML' : '文本'}
      </Pill>
    </>
  );
}

function RuleDetails({ rule }: { rule: RegexRuleSummary }) {
  if (!rule.readable) return <>无法读取这条规则条目；原样保留，不做修改。</>;
  const placements = rule.placements.length > 0 ? rule.placements.join('、') : '未限定位置';
  return (
    <>
      位置：{placements} · 深度：{rule.depth}
      {rule.id ? ` · ID：${rule.id}` : ''}
    </>
  );
}

/** Read-only metadata list for stored global rules, with a switch that saves `disabled`. */
export function RegexRuleList({ rules, pendingIndex, onToggle }: RegexRuleListProps) {
  if (rules.length === 0) {
    return (
      <GlassCard>
        <EmptyState
          icon={<Regex size={22} aria-hidden="true" />}
          title="还没有全局正则规则"
          description="在旧版界面或设置文件中添加规则后，这里会显示元数据并可切换启用状态。"
        />
      </GlassCard>
    );
  }

  return (
    <GlassCard className="divide-y divide-line overflow-hidden">
      {rules.map((rule) => {
        const busy = pendingIndex !== null;
        const disabled = !rule.readable || busy;
        return (
          <div key={rule.index} className="flex min-w-0 items-start gap-3 px-4 py-3">
            <span
              aria-hidden="true"
              className="mt-0.5 grid size-8 shrink-0 place-items-center rounded-lg bg-surface font-mono text-xs text-fg-muted"
            >
              {rule.index + 1}
            </span>
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="truncate text-sm font-medium text-fg">{rule.name}</span>
                <RuleBadges rule={rule} />
              </div>
              <p className="mt-1 truncate text-xs text-fg-muted">
                <RuleDetails rule={rule} />
              </p>
            </div>
            {rule.readable ? (
              <button
                type="button"
                role="switch"
                aria-checked={!rule.disabled}
                aria-label={`启用规则 ${rule.name}`}
                aria-busy={pendingIndex === rule.index || undefined}
                disabled={disabled}
                onClick={() => onToggle(rule.index, !rule.disabled)}
                className="grid size-9 shrink-0 place-items-center rounded-full transition-colors hover:bg-surface-hover disabled:pointer-events-none disabled:opacity-50"
              >
                <SwitchKnob checked={!rule.disabled} />
              </button>
            ) : null}
          </div>
        );
      })}
    </GlassCard>
  );
}
