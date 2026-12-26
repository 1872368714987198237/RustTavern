import type { MacroEffect, RegexEffect } from '../../model/promptInspect';
import { matchesInspectorQuery } from '../../model/promptInspect';
import { SnippetBlock } from './InspectorBits';
import { InspectorPanel } from './InspectorTabs';

export interface PromptEffectsTabProps {
  macros: readonly MacroEffect[];
  regexes: readonly RegexEffect[];
  query: string;
}

/** Before → After of every macro transform, and the hit count of every prompt regex script. */
export function PromptEffectsTab({ macros, regexes, query }: PromptEffectsTabProps) {
  const visibleMacros = macros.filter((effect) => matchesInspectorQuery(query, effect.name, effect.before, effect.after));
  const visibleRegexes = regexes.filter((effect) => matchesInspectorQuery(query, effect.name, effect.id));

  return (
    <InspectorPanel>
      <h3 className="text-sm font-semibold text-fg">宏效果（{visibleMacros.length}）</h3>
      {visibleMacros.length === 0 ? (
        <p className="px-2 py-6 text-center text-xs text-fg-muted">{macros.length === 0 ? '后端尚未返回宏效果，或没有宏被替换。' : '没有匹配的宏。'}</p>
      ) : (
        <ul className="flex flex-col gap-2" aria-label="宏效果">
          {visibleMacros.map((effect, index) => (
            <li key={`${effect.name}-${index}`} className="rounded-2xl border border-line bg-white/3 p-3">
              <div className="flex items-center gap-2">
                <code className="font-mono text-xs text-accent-hover">{effect.name}</code>
              </div>
              <div className="mt-2 flex flex-col gap-2 md:flex-row">
                <SnippetBlock label="Before" value={effect.before} />
                <SnippetBlock label="After" value={effect.after} />
              </div>
            </li>
          ))}
        </ul>
      )}

      <h3 className="mt-2 text-sm font-semibold text-fg">正则命中</h3>
      {visibleRegexes.length === 0 ? (
        <p className="px-2 py-6 text-center text-xs text-fg-muted">{regexes.length === 0 ? '后端尚未返回正则效果。' : '没有匹配的正则脚本。'}</p>
      ) : (
        <ul className="flex flex-col gap-2" aria-label="正则命中">
          {visibleRegexes.map((effect) => (
            <li key={effect.id} className="flex items-center gap-2 rounded-2xl border border-line bg-white/3 px-3 py-2">
              <span className="min-w-0 flex-1 truncate text-sm text-fg">{effect.name}</span>
              <span className="rounded-full bg-accent-soft px-2 py-0.5 text-xs tabular-nums text-accent-hover">{effect.hits} 次命中</span>
            </li>
          ))}
        </ul>
      )}
    </InspectorPanel>
  );
}
