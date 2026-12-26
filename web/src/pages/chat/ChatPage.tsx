import { useRef, type ReactNode } from 'react';
import {
  ChatWorkspace,
  useChatStore,
  type ChatStreamControls,
  type HtmlBlockRenderProps,
} from '@/features/chat';
import { useUiStore } from '@/shared/model/uiStore';
import { LazyStatusBarFrame } from './LazyStatusBarFrame';
import { ModelPresetPill } from './ModelPresetPill';
import { useBackendEvents } from './useBackendEvents';
import { useChatAutoOpen } from './useChatAutoOpen';
import { useChatHostSync } from './useChatHostSync';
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

  useChatAutoOpen(character, fileName);
  useBackendEvents();
  const { onContextChange } = useChatHostSync();
  const bridge = useInteractiveBridge({
    character,
    chat: fileName,
    streamControlsRef,
  });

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
        topBarExtra={<ModelPresetPill />}
        interactiveTrigger={bridge.interactiveTrigger}
        eventQueueBar={bridge.eventQueueBar}
        onCustomSlashCommand={bridge.onCustomSlashCommand}
        delegatedTools={bridge.delegatedTools}
        onDelegatedToolCall={bridge.onDelegatedToolCall}
        streamControlsRef={streamControlsRef}
      />
      {bridge.interactivePanel}
    </>
  );
}
