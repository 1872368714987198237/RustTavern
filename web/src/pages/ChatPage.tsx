import { useState } from 'react';
import type { PageProps } from '@/app/router';
import { useUiStore } from '@/shared/model/uiStore';
import { ChatStageFrame } from '@/shared/ui/ChatStageFrame';
import { MessageBubble } from '@/shared/ui/MessageBubble';
import { DEMO_CHARACTER, DEMO_MESSAGES, demoNotice, type DemoMessage } from './demoData';

/**
 * Page slot: the immersive chat. Backdrop, chrome and composer belong to the
 * design system; the message list is the part the chat feature will replace.
 */
export function ChatPage(_props: PageProps) {
  const [sent, setSent] = useState<readonly DemoMessage[]>([]);
  const openDrawer = useUiStore((state) => state.openMobileDrawer);

  // No write endpoint yet: sent text stays on screen locally, and says so.
  function handleSend(text: string) {
    setSent((previous) => [...previous, { id: `local-${previous.length + 1}`, side: 'right', content: text }]);
    demoNotice('发送消息');
  }

  return (
    <ChatStageFrame
      title={DEMO_CHARACTER.name}
      subtitle={DEMO_CHARACTER.subtitle}
      tag={DEMO_CHARACTER.tag}
      hint="雨还在下。青岚正带着你穿过巷子……"
      onMenu={openDrawer}
      onOpenHistory={() => demoNotice('聊天历史')}
      onNewChat={() => demoNotice('新建聊天')}
      onSend={handleSend}
    >
      {DEMO_MESSAGES.map((message) => (
        <MessageBubble key={message.id} side={message.side} name={DEMO_CHARACTER.name} tag={DEMO_CHARACTER.tag}>
          {message.content}
        </MessageBubble>
      ))}
      {sent.map((message) => (
        <MessageBubble key={message.id} side={message.side}>
          {message.content}
        </MessageBubble>
      ))}
    </ChatStageFrame>
  );
}
