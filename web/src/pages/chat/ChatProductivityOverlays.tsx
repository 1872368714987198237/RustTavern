import { BackupsDrawer, BranchTreeDrawer, ChatSearchModal } from '@/features/chat';
import { MultiModelCompareModal } from '@/features/compare';
import type { ChatProductivity } from './chatProductivityModel';

export interface ChatProductivityOverlaysProps {
  productivity: ChatProductivity;
  character: string | null;
  fileName: string | null;
}

/** Wave C chat overlays: cross-chat search, branch tree and multi-model compare. */
export function ChatProductivityOverlays({
  productivity,
  character,
  fileName,
}: ChatProductivityOverlaysProps) {
  return (
    <>
      <ChatSearchModal
        open={productivity.searchOpen}
        onClose={productivity.closeSearch}
        onSearch={productivity.onSearch}
        onSelectHit={productivity.onSelectHit}
        initialScope={fileName ? 'chat' : character ? 'character' : 'all'}
      />
      <BranchTreeDrawer
        open={productivity.branchesOpen}
        onClose={productivity.closeBranches}
        character={character}
        chats={productivity.chats}
        activeFileName={fileName}
        onSelectChat={productivity.onSelectBranch}
        onCreateBranch={productivity.onCreateBranch}
        busy={productivity.branchBusy}
      />
      <MultiModelCompareModal
        open={productivity.compareOpen}
        onClose={productivity.closeCompare}
        character={character}
        chat={fileName}
        profiles={productivity.profiles}
        onAdopt={productivity.onAdopt}
      />
      <BackupsDrawer
        open={productivity.backupsOpen}
        onClose={productivity.closeBackups}
        character={character}
        fileName={fileName}
      />
    </>
  );
}
