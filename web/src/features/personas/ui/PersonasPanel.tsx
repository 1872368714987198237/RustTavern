import { useEffect, useState, type FormEvent } from 'react';
import { RefreshCw, UserRound } from 'lucide-react';
import { Avatar, Button, EmptyState, GlassCard, Pill, Spinner } from '@/shared/ui';
import { toast } from '@/shared/model/uiStore';
import { getSettings, listPersonas, patchSettings } from '../api';
import {
  avatarUrl,
  buildDescriptionPatch,
  buildPersonaSwitchPatch,
  displayNameFor,
  displayUserName,
  errorMessage,
  parsePersonaSnapshot,
  type PersonaSnapshot,
  type PersonaSummary,
  type SettingsResponse,
} from '../types';

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';

export function PersonasPanel() {
  const [personas, setPersonas] = useState<PersonaSummary[]>([]);
  const [settings, setSettings] = useState<SettingsResponse | null>(null);
  const [snapshot, setSnapshot] = useState<PersonaSnapshot | null>(null);
  const [description, setDescription] = useState('');
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [pending, setPending] = useState<'switch' | 'description' | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setLoadError(null);
    Promise.all([listPersonas({ signal: controller.signal }), getSettings({ signal: controller.signal })])
      .then(([personaList, settingsResponse]) => {
        if (controller.signal.aborted) return;
        setPersonas(Array.isArray(personaList) ? personaList : []);
        setSettings(settingsResponse);
        const parsed = parsePersonaSnapshot(settingsResponse.sillytavern);
        setSnapshot(parsed);
        setDescription(parsed.description);
      })
      .catch((cause) => {
        if (!controller.signal.aborted) setLoadError(errorMessage(cause));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [reloadKey]);

  async function handleSwitch(persona: PersonaSummary) {
    if (!settings || pending) return;
    if (persona.avatar === snapshot?.activeAvatar) return;
    setPending('switch');
    try {
      const updated = await patchSettings(buildPersonaSwitchPatch(settings.sillytavern, persona.avatar));
      const parsed = parsePersonaSnapshot(updated.sillytavern);
      setSettings(updated);
      setSnapshot(parsed);
      setDescription(parsed.description);
      toast.success('已切换人设', { description: displayNameFor(parsed, persona) });
    } catch (cause) {
      toast.error('切换人设失败', { description: errorMessage(cause) });
    } finally {
      setPending(null);
    }
  }

  async function handleSaveDescription(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!snapshot || pending) return;
    if (description === snapshot.description) return;
    setPending('description');
    try {
      const updated = await patchSettings(buildDescriptionPatch(snapshot.activeAvatar, description));
      const parsed = parsePersonaSnapshot(updated.sillytavern);
      setSettings(updated);
      setSnapshot(parsed);
      setDescription(parsed.description);
      toast.success('人设描述已保存');
    } catch (cause) {
      toast.error('保存人设描述失败', { description: errorMessage(cause) });
    } finally {
      setPending(null);
    }
  }

  if (loading && !snapshot) {
    return (
      <GlassCard className="flex items-center gap-2 p-4 text-sm text-fg-muted">
        <Spinner />
        正在读取人设…
      </GlassCard>
    );
  }

  if (loadError) {
    return (
      <GlassCard className="flex flex-wrap items-center justify-between gap-3 p-4">
        <p role="alert" className="text-sm text-danger">
          读取人设失败：{loadError}
        </p>
        <Button size="sm" variant="secondary" onClick={() => setReloadKey((value) => value + 1)}>
          重试
        </Button>
      </GlassCard>
    );
  }

  if (!snapshot) return null;

  const dirty = description !== snapshot.description;

  return (
    <div className="space-y-4">
      <GlassCard className="space-y-4 p-4">
        <div className="flex items-center gap-3">
          <Avatar
            name={displayUserName(snapshot)}
            src={snapshot.activeAvatar ? avatarUrl(snapshot.activeAvatar) : undefined}
            size="lg"
          />
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="truncate text-base font-semibold text-fg">{displayUserName(snapshot)}</h2>
              <Pill tone="accent" size="xs">
                当前人设
              </Pill>
            </div>
            <p className="mt-0.5 truncate text-xs text-fg-muted">
              {snapshot.activeAvatar ? `头像：${snapshot.activeAvatar}` : '尚未选择人设头像'}
            </p>
          </div>
        </div>

        <form onSubmit={(event) => void handleSaveDescription(event)} className="space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <label htmlFor="persona-description" className="text-xs font-medium text-fg-muted">
              人设描述（power_user.persona_description）
            </label>
            <Button
              type="submit"
              size="sm"
              pending={pending === 'description'}
              disabled={!dirty || pending !== null}
            >
              保存描述
            </Button>
          </div>
          <textarea
            id="persona-description"
            rows={4}
            value={description}
            onChange={(event) => setDescription(event.target.value)}
            placeholder="描述 {{user}} 在人设中的身份、外貌或背景…"
            className={FIELD}
          />
          <p className="text-xs text-fg-faint">
            用户名来自 <code className="font-mono">name1</code>；描述同时写入当前头像的{' '}
            <code className="font-mono">persona_descriptions</code>。
          </p>
        </form>
      </GlassCard>

      <section aria-labelledby="personas-list-heading" className="space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <h2 id="personas-list-heading" className="text-sm font-semibold text-fg">
              用户人设
            </h2>
            <Pill size="xs">{personas.length} 个</Pill>
          </div>
          <Button variant="ghost" size="sm" onClick={() => setReloadKey((value) => value + 1)}>
            <RefreshCw size={14} aria-hidden="true" />
            刷新
          </Button>
        </div>
        <p className="text-xs text-fg-muted">
          头像来自 <code className="font-mono">GET /api/v1/personas</code>；点击切换当前人设并同步用户名与描述。
        </p>

        {personas.length === 0 ? (
          <GlassCard>
            <EmptyState
              icon={<UserRound size={22} aria-hidden="true" />}
              title="还没有人设头像"
              description="在 User Avatars 目录添加头像后，可在这里选择并切换人设。"
            />
          </GlassCard>
        ) : (
          <GlassCard className="divide-y divide-line overflow-hidden">
            {personas.map((persona) => {
              const active = persona.avatar === snapshot.activeAvatar;
              const name = displayNameFor(snapshot, persona);
              return (
                <button
                  key={persona.avatar}
                  type="button"
                  onClick={() => void handleSwitch(persona)}
                  aria-pressed={active}
                  aria-label={`选择人设 ${name}`}
                  disabled={pending !== null || active}
                  className="flex w-full min-w-0 items-center gap-3 px-4 py-3 text-left transition-colors duration-150 hover:bg-white/5 disabled:cursor-default disabled:hover:bg-transparent"
                >
                  <Avatar name={name} src={avatarUrl(persona.avatar)} size="md" />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-medium text-fg">{name}</span>
                    <span className="mt-0.5 block truncate text-xs text-fg-muted">{persona.avatar}</span>
                  </span>
                  {active ? (
                    <Pill tone="accent" size="xs">
                      当前使用
                    </Pill>
                  ) : (
                    <Pill size="xs">切换</Pill>
                  )}
                </button>
              );
            })}
          </GlassCard>
        )}
      </section>
    </div>
  );
}

export default PersonasPanel;
