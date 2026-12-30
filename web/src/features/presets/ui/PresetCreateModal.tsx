import { useId, useState } from 'react';
import { Button } from '@/shared/ui/Button';
import { Modal } from '@/shared/ui/Modal';

export interface PresetCreateModalProps {
  open: boolean;
  description: string;
  presets: readonly string[];
  onClose: () => void;
  onCreate: (name: string) => void;
}

const FIELD =
  'w-full rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60 focus:bg-surface-hover';

/** Asks for a preset name; refuses empty names and duplicates in the current kind. */
export function PresetCreateModal({ open, description, presets, onClose, onCreate }: PresetCreateModalProps) {
  const inputId = useId();
  const [name, setName] = useState('');
  const [error, setError] = useState('');

  const submit = () => {
    const trimmed = name.trim();
    if (trimmed === '') return setError('请输入预设名称');
    if (presets.includes(trimmed)) return setError('当前分类已存在同名预设');
    setName('');
    setError('');
    onCreate(trimmed);
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      title="新建预设"
      description={description}
      footer={
        <>
          <Button variant="secondary" size="sm" onClick={onClose}>取消</Button>
          <Button size="sm" onClick={submit}>创建</Button>
        </>
      }
    >
      <div className="space-y-2">
        <label htmlFor={inputId} className="block text-xs font-medium text-fg-muted">预设名称</label>
        <input
          id={inputId}
          value={name}
          autoFocus
          placeholder="例如：深夜叙事"
          onChange={(event) => {
            setName(event.target.value);
            if (error) setError('');
          }}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              // A CJK IME confirms its candidate with Enter; `keyCode 229` covers engines that omit `isComposing`.
              if (event.nativeEvent.isComposing || event.keyCode === 229) return;
              event.preventDefault();
              submit();
            }
          }}
          className={FIELD}
        />
        {error ? <p role="alert" className="text-xs text-danger">{error}</p> : null}
      </div>
    </Modal>
  );
}
