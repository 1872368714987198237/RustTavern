import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Eye, EyeOff, GitBranch, History, MoreHorizontal, Pencil, Trash2 } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { IconButton } from '@/shared/ui';

export interface MessageActionsMenuProps {
  hidden: boolean;
  disabled?: boolean;
  onEdit: () => void;
  onDelete: () => void;
  onToggleHidden: () => void;
  onBranch: () => void;
  onCheckpoint: () => void;
}

function MenuItem({
  icon,
  label,
  danger = false,
  onClick,
}: {
  icon: ReactNode;
  label: string;
  danger?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      role="menuitem"
      onClick={onClick}
      className={cn(
        'flex w-full items-center gap-2 rounded-xl px-3 py-2 text-left text-sm transition-colors',
        danger ? 'text-danger hover:bg-danger-soft' : 'text-fg hover:bg-surface-hover active:bg-surface-active',
      )}
    >
      <span aria-hidden="true" className="grid size-4 shrink-0 place-items-center">
        {icon}
      </span>
      <span>{label}</span>
    </button>
  );
}

/** Per-message actions: edit, hide/unhide, branch here, delete. */
export function MessageActionsMenu({
  hidden,
  disabled = false,
  onEdit,
  onDelete,
  onToggleHidden,
  onBranch,
  onCheckpoint,
}: MessageActionsMenuProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    function handlePointerDown(event: PointerEvent) {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false);
    }
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') setOpen(false);
    }
    document.addEventListener('pointerdown', handlePointerDown);
    document.addEventListener('keydown', handleKeyDown);
    return () => {
      document.removeEventListener('pointerdown', handlePointerDown);
      document.removeEventListener('keydown', handleKeyDown);
    };
  }, [open]);

  function run(action: () => void) {
    setOpen(false);
    action();
  }

  return (
    <div ref={rootRef} className="relative">
      <IconButton
        label="消息操作"
        size="sm"
        tone="ghost"
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={disabled}
        onClick={() => setOpen((value) => !value)}
      >
        <MoreHorizontal size={16} aria-hidden="true" />
      </IconButton>
      {open ? (
        <div
          role="menu"
          aria-label="消息操作"
          className="absolute top-full right-0 z-20 mt-1 min-w-36 rounded-2xl glass-strong p-1 shadow-float"
        >
          <MenuItem
            icon={<Pencil size={15} aria-hidden="true" />}
            label="编辑"
            onClick={() => run(onEdit)}
          />
          <MenuItem
            icon={
              hidden ? (
                <Eye size={15} aria-hidden="true" />
              ) : (
                <EyeOff size={15} aria-hidden="true" />
              )
            }
            label={hidden ? '取消隐藏' : '隐藏'}
            onClick={() => run(onToggleHidden)}
          />
          <MenuItem
            icon={<GitBranch size={15} aria-hidden="true" />}
            label="分支到此"
            onClick={() => run(onBranch)}
          />
          <MenuItem
            icon={<History size={15} aria-hidden="true" />}
            label="回档到此并存分支"
            onClick={() => run(onCheckpoint)}
          />
          <MenuItem
            icon={<Trash2 size={15} aria-hidden="true" />}
            label="删除"
            danger
            onClick={() => run(onDelete)}
          />
        </div>
      ) : null}
    </div>
  );
}
