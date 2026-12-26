import { Plus } from 'lucide-react';
import { ListRow } from '@/shared/ui/ListRow';
import { IconButton } from '@/shared/ui/IconButton';
import { PortraitArt } from '@/shared/ui/PortraitArt';
import { DEMO_CHATS, demoNotice } from '../demoData';

/** Slot for the chat list (middle column on desktop, sheet on phones). */
export function ChatListPanel() {
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center justify-between px-4 pt-[calc(0.875rem+var(--safe-top))] pb-2 lg:pt-4">
        <h2 className="text-base font-semibold text-fg">聊天</h2>
        <IconButton label="新建聊天" size="sm" onClick={() => demoNotice('新建聊天')}>
          <Plus size={18} aria-hidden="true" />
        </IconButton>
      </div>
      <nav aria-label="聊天列表" className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        <ul className="flex flex-col">
          {DEMO_CHATS.map((chat) => (
            <li key={chat.id}>
              <ListRow
                href="#/chat"
                className="rounded-xl"
                leading={<PortraitArt hue={chat.hue} className="size-11 rounded-full" />}
                title={chat.name}
                description={chat.preview}
                trailing={<span className="shrink-0 text-xs tabular-nums text-fg-faint">{chat.time}</span>}
              />
            </li>
          ))}
        </ul>
      </nav>
    </div>
  );
}
