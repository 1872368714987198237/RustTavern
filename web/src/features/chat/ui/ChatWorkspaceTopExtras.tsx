import type { ReactNode } from 'react';
import type { ChatMetadata } from '@/entities/chat';
import { TopicPromptPopover } from './TopicPromptPopover';

export interface ChatWorkspaceTopExtrasProps {
  interactiveTrigger?: ReactNode;
  topBarExtra?: ReactNode;
  topic: {
    character: string;
    fileName: string;
    metadata: ChatMetadata | null | undefined;
    preset?: string | null;
    onSaveMetadata?: (metadata: ChatMetadata) => Promise<boolean>;
  } | null;
}

/** Top-bar extras: interactive panel trigger, model pill and assistant topic chip. */
export function ChatWorkspaceTopExtras({
  interactiveTrigger,
  topBarExtra,
  topic,
}: ChatWorkspaceTopExtrasProps) {
  if (!interactiveTrigger && !topBarExtra && !topic) return null;
  return (
    <>
      {interactiveTrigger}
      {topBarExtra}
      {topic ? (
        <TopicPromptPopover
          key={`${topic.character}:${topic.fileName}`}
          character={topic.character}
          chat={topic.fileName}
          metadata={topic.metadata}
          preset={topic.preset}
          onSaveMetadata={topic.onSaveMetadata}
        />
      ) : null}
    </>
  );
}
