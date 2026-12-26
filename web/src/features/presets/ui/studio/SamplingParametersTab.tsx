import { GlassCard } from '@/shared/ui/GlassCard';
import { EXTRA_FIELDS, SAMPLING_GROUP, SAMPLING_GROUP_LABELS, SAMPLING_GROUP_ORDER, SAMPLING_LABELS } from '../../model/presetExtras';
import { SAMPLING_KEYS } from '../../model/presetDefaults';
import type { StudioEdit, StudioState } from '../../model/presetStudio';
import { SamplingField } from './SamplingField';

/** 「采样与上下文参数」tab: grouped cards, all wired into the same auto-save. */
export function SamplingParametersTab({ state, edit }: { state: StudioState; edit: (action: StudioEdit) => void }) {
  return (
    <div className="grid gap-3 lg:grid-cols-2">
      {SAMPLING_GROUP_ORDER.map((group) => (
        <GlassCard key={group} className="space-y-3 p-4">
          <h3 className="text-sm font-semibold text-fg">{SAMPLING_GROUP_LABELS[group]}</h3>
          <div className="grid gap-3 sm:grid-cols-2">
            {SAMPLING_KEYS.filter((key) => SAMPLING_GROUP[key] === group).map((key) => (
              <SamplingField
                key={key}
                label={SAMPLING_LABELS[key]}
                fieldKey={key}
                value={state.sampling[key]}
                step={key.startsWith('openai_') ? '1' : '0.01'}
                onChange={(value) => edit({ type: 'sampling', key, value })}
              />
            ))}
            {EXTRA_FIELDS.filter((field) => field.group === group).map((field) => (
              <SamplingField
                key={field.key}
                label={field.label}
                fieldKey={field.key}
                value={state.extras[field.key] ?? ''}
                kind={field.kind}
                step={field.step}
                options={field.options}
                onChange={(value) => edit({ type: 'extra', key: field.key, value })}
              />
            ))}
          </div>
        </GlassCard>
      ))}
    </div>
  );
}
