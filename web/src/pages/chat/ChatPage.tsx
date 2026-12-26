import { useRef, type ReactNode } from 'react';
import {
  AuthorNotePopover,
  ChatWorkspace,
  ContextTokenBar,
  useChatStore,
  type ChatStreamControls,
  type HtmlBlockRenderProps,
} from '@/features/chat';
import { useUiStore } from '@/shared/model/uiStore';
import { ChatProductivityActions } from './ChatProductivityActions';
import { ChatProductivityOverlays } from './ChatProductivityOverlays';
import { LazyStatusBarFrame } from './LazyStatusBarFrame';
import { ModelPresetPill } from './ModelPresetPill';
import { useBackendEvents } from './useBackendEvents';
import { useChatAutoOpen } from './useChatAutoOpen';
import { useChatHostSync } from './useChatHostSync';
import { useChatProductivity } from './useChatProductivity';
import { useChatShellSettings } from './useChatShellSettings';
import { useInteractiveBridge } from './useInteractiveBridge';

function renderStatusBarBlock({ html, messageId, blockIndex }: HtmlBlockRenderProps): ReactNode {
  return <LazyStatusBarFrame html={html} messageId={messageId} blockIndex={blockIndex} />;
}

/** Immersive chat stage: composes chat workspace, statusbar runtime and character navigation. */
export function ChatPage() {
  const character = useChatStore((state) => state.activeCharacter);
  const fileName = useChatStore((state) => state.activeChatFile);
  const openDrawer = useUiStore((state) => state.openMobileDrawer);
  const shell = useChatShellSettings();
  const streamControlsRef = useRef<ChatStreamControls | null>(null);
  const productivity = useChatProductivity({
    character,
    fileName,
    userName: shell.userName || null,
    preset: shell.preset || null,
    maxContext: shell.maxContext,
  });

  useChatAutoOpen(character, fileName);
  useBackendEvents();
  const { onContextChange } = useChatHostSync();
  const bridge = useInteractiveBridge({
    character,
    chat: fileName,
    streamControlsRef,
  });

  const topBarExtra = (
    <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
      {productivity.context ? (
        <ContextTokenBar
          total={productivity.context.total}
          maxContext={productivity.context.maxContext}
          breakdown={productivity.context.breakdown}
          ttftMs={productivity.context.ttftMs}
          tokensPerSec={productivity.context.tokensPerSec}
        />
      ) : null}
      <AuthorNotePopover
        metadata={productivity.metadata}
        onSave={productivity.onSaveAuthorNote}
        disabled={productivity.authorNoteDisabled}
      />
      <ModelPresetPill />
    </div>
  );

  const quickActionExtras = (
    <ChatProductivityActions
      hasCharacter={Boolean(character)}
      hasChat={Boolean(character && fileName)}
      onOpenSearch={productivity.openSearch}
      onOpenBranches={productivity.openBranches}
      onOpenCompare={productivity.openCompare}
      onOpenBackups={productivity.openBackups}
      onExport={productivity.onExport}
    />
  );

  return (
    <>
      <ChatWorkspace
        character={character}
        fileName={fileName}
        userName={shell.userName || null}
        preset={shell.preset || null}
        renderHtmlBlock={renderStatusBarBlock}
        onContextChange={onContextChange}
        onMenu={openDrawer}
        topBarExtra={topBarExtra}
        quickActionExtras={quickActionExtras}
        quickReplySets={productivity.quickReplySets}
        interactiveTrigger={bridge.interactiveTrigger}
        eventQueueBar={bridge.eventQueueBar}
        onCustomSlashCommand={bridge.onCustomSlashCommand}
        delegatedTools={bridge.delegatedTools}
        onDelegatedToolCall={bridge.onDelegatedToolCall}
        streamControlsRef={streamControlsRef}
      />
      <ChatProductivityOverlays
        productivity={productivity}
        character={character}
        fileName={fileName}
      />
      {bridge.interactivePanel}
    </>
  );
}
