import type { ReactNode } from 'react';
import type { ChatComposerState } from '../model/useChatComposer';
import { AttachmentTray } from './AttachmentTray';
import { QuickRepliesBar, type QuickReplySetData } from './QuickRepliesBar';
import { SlashAutocomplete } from './SlashAutocomplete';

export interface ChatComposerAboveProps {
  eventQueueBar?: ReactNode;
  composer: ChatComposerState;
  quickReplySets?: readonly QuickReplySetData[];
}

/** Composer extras above the capsule: queue bar, attachments, quick replies and slash completion. */
export function ChatComposerAbove({
  eventQueueBar,
  composer,
  quickReplySets,
}: ChatComposerAboveProps) {
  return (
    <>
      {eventQueueBar}
      <AttachmentTray
        attachments={composer.attachments}
        onRemove={composer.removeAttachment}
        onAddFiles={composer.addFiles}
      />
      {quickReplySets && quickReplySets.length > 0 ? (
        <QuickRepliesBar
          sets={quickReplySets}
          onRunQuickReply={(message) => composer.send(message)}
        />
      ) : null}
      <SlashAutocomplete
        value={composer.draft}
        cursor={composer.cursor}
        textareaRef={composer.textareaRef}
        onInsert={composer.insertSlash}
      />
    </>
  );
}
