import { useRef } from 'react';
import { useStudioActions } from '../../model/useStudioActions';
import { PresetStudio } from './PresetStudio';

export interface StudioShellProps {
  name: string;
  presets: readonly string[];
  onSelect: (name: string) => void;
  onClose: () => void;
  onNew: () => void;
  onDelete: () => void;
}

/** The studio plus its document actions (copy / import / export). */
export function StudioShell({ name, presets, onSelect, onClose, onNew, onDelete }: StudioShellProps) {
  const fileInput = useRef<HTMLInputElement>(null);
  const actions = useStudioActions(name, presets, onSelect, onClose);

  return (
    <>
      <PresetStudio
        name={name}
        presets={presets}
        onSelect={onSelect}
        onClose={onClose}
        onNew={onNew}
        onCopy={actions.copy}
        onExport={actions.exportJson}
        onImport={() => fileInput.current?.click()}
        onDelete={onDelete}
      />
      {actions.error ? (
        <p role="alert" className="text-sm text-danger">
          {actions.error}
        </p>
      ) : null}
      <input
        ref={fileInput}
        aria-label="导入预设文件"
        type="file"
        accept="application/json,.json"
        className="hidden"
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = '';
          if (file) actions.importFile(file);
        }}
      />
    </>
  );
}
