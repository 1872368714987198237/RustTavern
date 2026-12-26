import type { ReactNode } from 'react';
import { useRef } from 'react';
import { PortraitArt } from './PortraitArt';
import { StageTopBar } from './chat-stage/StageTopBar';
import { StageComposer, type StageComposerExtras } from './chat-stage/StageComposer';
import { StageChips, type StageAction } from './chat-stage/StageChips';
import { useScrollParallax } from './chat-stage/useScrollParallax';
import './chat-stage.css';

export type StageStatus = 'idle' | 'streaming';

export interface ChatStageFrameProps {
  title: string;
  subtitle?: string;
  tag?: string;
  /** Full-bleed portrait; omitted → built-in abstract backdrop. */
  backgroundUrl?: string;
  status?: StageStatus;
  onSend?: (text: string) => void;
  onStop?: () => void;
  onAction?: (action: StageAction) => void;
  onOpenHistory?: () => void;
  onNewChat?: () => void;
  /** Phone: opens the chat list drawer. */
  onMenu?: () => void;
  /** Caption above the chips (猫箱's story hint). */
  hint?: ReactNode;
  /** Replaces the default action chips. */
  chips?: ReactNode;
  /** Optional compact widget in the top bar (e.g. active model/preset pill). */
  topBarExtra?: ReactNode;
  placeholder?: string;
  /** Extra composer slots: attachments tray, slash popover, controlled draft, file drop/paste. */
  composer?: StageComposerExtras;
  /** Message list slot. */
  children: ReactNode;
}

/**
 * The signature chat stage: full-bleed portrait with a slow Ken Burns drift and
 * scroll parallax, deep bottom vignette, floating top bar, message slot, action
 * chips and a frosted capsule composer with a circular send/stop button.
 */
export function ChatStageFrame({
  title,
  subtitle,
  tag,
  backgroundUrl,
  status = 'idle',
  onSend,
  onStop,
  onAction,
  onOpenHistory,
  onNewChat,
  onMenu,
  hint,
  chips,
  topBarExtra,
  placeholder,
  composer,
  children,
}: ChatStageFrameProps) {
  const scrollerRef = useRef<HTMLDivElement>(null);
  const backdropRef = useRef<HTMLDivElement>(null);
  useScrollParallax(scrollerRef, backdropRef);

  return (
    <section className="stage" aria-label={`${title} 的聊天`}>
      <div ref={backdropRef} className="stage-backdrop" aria-hidden="true">
        {backgroundUrl ? (
          <img src={backgroundUrl} alt="" decoding="async" fetchPriority="high" />
        ) : (
          <PortraitArt hue={262} className="absolute inset-0" />
        )}
      </div>
      <div className="stage-vignette" aria-hidden="true" />
      <StageTopBar title={title} subtitle={subtitle} tag={tag} extra={topBarExtra} onMenu={onMenu} onOpenHistory={onOpenHistory} onNewChat={onNewChat} />
      <div ref={scrollerRef} className="stage-messages">
        {children}
      </div>
      <div className="stage-bottom">
        {hint ? <p className="stage-hint">{hint}</p> : null}
        {chips ?? <StageChips onAction={onAction} />}
        <StageComposer
          status={status}
          onSend={onSend}
          onStop={onStop}
          {...composer}
          placeholder={placeholder ?? composer?.placeholder}
        />
      </div>
    </section>
  );
}
