import type { ReactNode } from 'react';
import { History, Menu, Plus } from 'lucide-react';
import { IconButton } from '../IconButton';
import { Pill } from '../Pill';

export interface StageTopBarProps {
  title: string;
  subtitle?: string;
  tag?: string;
  /** Optional quick pill (e.g. active model/preset) beside the chat actions. */
  extra?: ReactNode;
  onMenu?: () => void;
  onOpenHistory?: () => void;
  onNewChat?: () => void;
}

/** Minimal floating top bar: centred character name, history / new on the right. */
export function StageTopBar({ title, subtitle, tag, extra, onMenu, onOpenHistory, onNewChat }: StageTopBarProps) {
  return (
    <header className="stage-top">
      {onMenu ? (
        <IconButton label="打开聊天列表" tone="glass" className="lg:hidden shrink-0" onClick={onMenu}>
          <Menu size={20} aria-hidden="true" />
        </IconButton>
      ) : null}
      <div className="stage-title">
        <h1 className="stage-title-text">
          {title}
          {tag ? <Pill size="xs" tone="rose" className="ml-2 align-middle">{tag}</Pill> : null}
        </h1>
        {subtitle ? <p className="stage-title-sub">{subtitle}</p> : null}
      </div>
      <div className="flex shrink-0 flex-wrap items-center justify-end gap-1">
        {extra}
        {onOpenHistory ? (
          <IconButton label="聊天历史" tone="glass" onClick={onOpenHistory}>
            <History size={20} aria-hidden="true" />
          </IconButton>
        ) : null}
        {onNewChat ? (
          <IconButton label="新建聊天" tone="glass" onClick={onNewChat}>
            <Plus size={20} aria-hidden="true" />
          </IconButton>
        ) : null}
      </div>
    </header>
  );
}
