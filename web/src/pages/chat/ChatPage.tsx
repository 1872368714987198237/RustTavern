import type { ReactNode } from 'react';
import { ChatWorkspace, useChatStore, type HtmlBlockRenderProps } from '@/features/chat';
import { StatusBarFrame, createStatusBarIframeName } from '@/features/statusbar';
import { useUiStore } from '@/shared/model/uiStore';
import { ModelPresetPill } from './ModelPresetPill';
import { useBackendEvents } from './useBackendEvents';
import { useChatAutoOpen } from './useChatAutoOpen';
import { useChatHostSync } from './useChatHostSync';
import { useChatShellSettings } from './useChatShellSettings';

function renderStatusBarBlock({ html, messageId, blockIndex }: HtmlBlockRenderProps): ReactNode {
  return (
    <StatusBarFrame
      source={html}
      messageId={messageId}
      iframeName={createStatusBarIframeName(messageId, blockIndex)}
    />
  );
}

/** Immersive chat stage: composes chat workspace, statusbar runtime and character navigation. */
export function ChatPage() {
  const character = useChatStore((state) => state.activeCharacter);
  const fileName = useChatStore((state) => state.activeChatFile);
  const openDrawer = useUiStore((state) => state.openMobileDrawer);
  const shell = useChatShellSettings();

  useChatAutoOpen(character, fileName);
  useBackendEvents();
  const { onContextChange } = useChatHostSync();

  return (
    <ChatWorkspace
      character={character}
      fileName={fileName}
      userName={shell.userName || null}
      preset={shell.preset || null}
      renderHtmlBlock={renderStatusBarBlock}
      onContextChange={onContextChange}
      onMenu={openDrawer}
      topBarExtra={<ModelPresetPill />}
    />
  );
}
