/**
 * Page-level orchestration for Wave C chat productivity: context meter,
 * quick replies, cross-chat search, branch tree, author's note, multi-model
 * compare and Markdown/JSON export. Composes several features without any
 * feature importing another.
 */
import { useCallback, useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  branchChat,
  chatKeys,
  downloadTextFile,
  errorMessage,
  formatChatAsJson,
  formatChatAsMarkdown,
  listQuickReplies,
  searchChats,
  useChatDetails,
  useChatList,
  useChatStore,
  usePromptAssemble,
  useSaveChat,
  withAuthorNoteMetadata,
  type AuthorNote,
  type ChatSearchHit,
  type ChatSearchScope,
} from '@/features/chat';
import { useConnectionsOverview } from '@/features/connections';
import { toast } from '@/shared/model/uiStore';
import {
  buildAdoptedMessage,
  buildSearchRequest,
  exportBaseName,
  toCompareProfiles,
  toProductivityContext,
  toQuickReplySets,
  toSearchHits,
  type ChatExportFormat,
  type ChatProductivity,
} from './chatProductivityModel';

export interface UseChatProductivityOptions {
  character: string | null;
  fileName: string | null;
  userName?: string | null;
  preset?: string | null;
  maxContext?: number | null;
}

export function useChatProductivity(options: UseChatProductivityOptions): ChatProductivity {
  const { character, fileName, userName, preset, maxContext } = options;
  const queryClient = useQueryClient();
  const selectChat = useChatStore((state) => state.selectChat);
  const lastStreamMetrics = useChatStore((state) => state.lastStreamMetrics);
  const [searchOpen, setSearchOpen] = useState(false);
  const [branchesOpen, setBranchesOpen] = useState(false);
  const [compareOpen, setCompareOpen] = useState(false);
  const [backupsOpen, setBackupsOpen] = useState(false);

  const chat = useChatDetails(character, fileName).data ?? null;
  const promptQuery = usePromptAssemble({
    character,
    chat: fileName,
    userName,
    preset,
    enabled: Boolean(character && fileName),
  });
  const quickRepliesQuery = useQuery({
    queryKey: ['chat', 'quick-replies'],
    queryFn: ({ signal }) => listQuickReplies(signal),
  });
  const chatListQuery = useChatList(character, { enabled: Boolean(character) && branchesOpen });
  const overviewQuery = useConnectionsOverview();
  const saveChatAsync = useSaveChat().mutateAsync;

  const branchMutation = useMutation({
    mutationFn: (variables: { file: string; floor: number }) => {
      if (!character) throw new Error('尚未选择角色');
      return branchChat({ character, chat: variables.file, upto: variables.floor });
    },
    onSuccess: async (result) => {
      if (!character) return;
      selectChat(character, result.chat);
      toast.success('已创建分支', { description: result.chat });
      setBranchesOpen(false);
      await queryClient.invalidateQueries({ queryKey: chatKeys.lists() });
    },
    onError: (error) => {
      toast.error('创建分支失败', { description: errorMessage(error) });
    },
  });
  const branchAsync = branchMutation.mutateAsync;

  const quickReplySets = useMemo(
    () => toQuickReplySets(quickRepliesQuery.data?.sets ?? []),
    [quickRepliesQuery.data],
  );
  const context = useMemo(
    () => toProductivityContext(promptQuery.data, maxContext, lastStreamMetrics),
    [promptQuery.data, maxContext, lastStreamMetrics],
  );
  const profiles = useMemo(
    () => toCompareProfiles(overviewQuery.data?.profiles ?? []),
    [overviewQuery.data],
  );

  const onSearch = useCallback(
    async (query: string, scope: ChatSearchScope): Promise<ChatSearchHit[]> => {
      const response = await searchChats(buildSearchRequest(query, scope, character, fileName));
      return toSearchHits(response.hits);
    },
    [character, fileName],
  );

  const onSelectHit = useCallback(
    (hit: ChatSearchHit) => selectChat(hit.characterName, hit.fileName),
    [selectChat],
  );

  const onSelectBranch = useCallback(
    (nextFile: string) => {
      if (!character) return;
      selectChat(character, nextFile);
      setBranchesOpen(false);
    },
    [character, selectChat],
  );

  const onCreateBranch = useCallback(
    async (file: string, floor: number) => {
      try {
        await branchAsync({ file, floor });
      } catch {
        // `branchMutation.onError` already surfaced the toast.
      }
    },
    [branchAsync],
  );

  const onSaveAuthorNote = useCallback(
    async (note: AuthorNote) => {
      if (!character || !fileName || !chat) throw new Error('尚未选择聊天');
      await saveChatAsync({
        character,
        fileName,
        chat,
        chatMetadata: withAuthorNoteMetadata(chat.chat_metadata, note),
        ...(chat.chat_hash ? { baseHash: chat.chat_hash } : {}),
      });
      await queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] });
      toast.success('作者注已保存');
    },
    [character, fileName, chat, saveChatAsync, queryClient],
  );

  const onAdopt = useCallback(
    async (text: string, model: string, reasoning: string) => {
      if (!character || !fileName || !chat) {
        toast.error('无法采纳回复', { description: '尚未选择聊天。' });
        return;
      }
      try {
        await saveChatAsync({
          character,
          fileName,
          chat,
          messages: [...chat.messages, buildAdoptedMessage(character, text, model, reasoning)],
          ...(chat.chat_hash ? { baseHash: chat.chat_hash } : {}),
        });
        await Promise.all([
          queryClient.invalidateQueries({ queryKey: chatKeys.detail(character, fileName) }),
          queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] }),
        ]);
      } catch (error) {
        toast.error('采纳回复失败', { description: errorMessage(error) });
      }
    },
    [character, fileName, chat, saveChatAsync, queryClient],
  );

  const onExport = useCallback(
    (format: ChatExportFormat) => {
      if (!chat) {
        toast.warning('无法导出', { description: '尚未选择聊天。' });
        return;
      }
      const base = exportBaseName(chat, fileName);
      if (format === 'markdown') {
        downloadTextFile(`${base}.md`, formatChatAsMarkdown(chat), 'text/markdown;charset=utf-8');
      } else {
        downloadTextFile(`${base}.json`, formatChatAsJson(chat), 'application/json;charset=utf-8');
      }
    },
    [chat, fileName],
  );

  return {
    context,
    quickReplySets,
    metadata: chat?.chat_metadata,
    authorNoteDisabled: !character || !fileName || !chat,
    profiles,
    chats: chatListQuery.data ?? [],
    searchOpen,
    branchesOpen,
    compareOpen,
    backupsOpen,
    branchBusy: branchMutation.isPending,
    openSearch: () => setSearchOpen(true),
    closeSearch: () => setSearchOpen(false),
    openBranches: () => setBranchesOpen(true),
    closeBranches: () => setBranchesOpen(false),
    openCompare: () => setCompareOpen(true),
    closeCompare: () => setCompareOpen(false),
    openBackups: () => setBackupsOpen(true),
    closeBackups: () => setBackupsOpen(false),
    onSearch,
    onSelectHit,
    onSelectBranch,
    onCreateBranch,
    onSaveAuthorNote,
    onAdopt,
    onExport,
  };
}
