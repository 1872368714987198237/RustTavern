import { useMemo, useState } from 'react';
import { Button, Modal } from '@/shared/ui';
import { validatePiExtensionSource } from '../lib/piSource';
import { extensionErrorMessage, type PiExtensionEditorValue } from '../model/types';

export interface ExtensionEditorModalProps {
  initial: PiExtensionEditorValue;
  onClose: () => void;
  onSubmit: (value: PiExtensionEditorValue) => Promise<void> | void;
}

const FIELD =
  'w-full rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60 focus:bg-surface-hover';

/** Editor for one single-file Pi JS extension with live syntax feedback. */
export function ExtensionEditorModal({ initial, onClose, onSubmit }: ExtensionEditorModalProps) {
  const [name, setName] = useState(initial.name);
  const [description, setDescription] = useState(initial.description);
  const [source, setSource] = useState(initial.source);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);

  const validation = useMemo(() => validatePiExtensionSource(source), [source]);
  const canSave = name.trim().length > 0 && validation.ok && !saving;
  const editing = initial.id !== null;

  async function handleSave() {
    if (!canSave) return;
    setSaving(true);
    setSaveError(null);
    try {
      await onSubmit({
        id: initial.id,
        name: name.trim(),
        description: description.trim(),
        source,
      });
    } catch (cause) {
      setSaveError(extensionErrorMessage(cause));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Modal
      open
      onClose={onClose}
      title={editing ? '编辑单文件扩展' : '新建单文件扩展'}
      description={editing ? `修改后保存会立即热重载 ${initial.name}` : '写一个 export default function(pi) { ... } 扩展'}
      className="max-w-2xl"
      footer={
        <>
          <Button variant="ghost" size="sm" onClick={onClose} disabled={saving}>
            取消
          </Button>
          <Button size="sm" onClick={() => void handleSave()} disabled={!canSave} pending={saving}>
            保存并热重载
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <label className="block space-y-1">
          <span className="text-xs font-medium text-fg-muted">扩展名称</span>
          <input
            aria-label="扩展名称"
            className={FIELD}
            value={name}
            placeholder="例如：牌桌助手"
            onChange={(event) => setName(event.target.value)}
          />
        </label>
        <label className="block space-y-1">
          <span className="text-xs font-medium text-fg-muted">说明（可选）</span>
          <input
            aria-label="扩展说明"
            className={FIELD}
            value={description}
            placeholder="这个扩展提供什么能力"
            onChange={(event) => setDescription(event.target.value)}
          />
        </label>
        <label className="block space-y-1">
          <span className="flex items-center justify-between gap-2 text-xs font-medium text-fg-muted">
            <span>单文件源码</span>
            <span role="status" className={validation.ok ? 'text-success' : 'text-danger'}>
              {validation.ok ? '语法检查通过' : validation.error ?? '语法错误'}
            </span>
          </span>
          <textarea
            aria-label="扩展源码"
            className={`${FIELD} min-h-64 resize-y font-mono text-xs leading-relaxed`}
            value={source}
            spellCheck={false}
            rows={16}
            onChange={(event) => setSource(event.target.value)}
          />
        </label>
        {saveError ? (
          <p role="alert" className="rounded-xl border border-danger/30 bg-danger-soft px-3 py-2 text-xs text-danger">
            保存失败：{saveError}
          </p>
        ) : null}
      </div>
    </Modal>
  );
}
