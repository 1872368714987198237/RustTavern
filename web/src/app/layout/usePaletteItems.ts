import type { LucideIcon } from 'lucide-react';
import {
  ExternalLink,
  MessageCircle,
  Moon,
  Plug,
  Plus,
  Settings,
  Sparkles,
  Sun,
  Terminal,
  UserRound,
  Users,
} from 'lucide-react';
import { characterSubtitle, type CharacterSummary } from '@/entities/character';
import { useCharacters } from '@/features/characters';
import { errorMessage, useChatStore, useCreateChat } from '@/features/chat';
import { toast, usePrefsStore, useUiStore } from '@/shared/model/uiStore';
import type { PaletteItem } from './commandPaletteModel';

const NAV_ITEMS: readonly { label: string; route: string; Icon: LucideIcon }[] = [
  { label: '聊天', route: '/chat', Icon: MessageCircle },
  { label: '角色库', route: '/characters', Icon: Users },
  { label: '创作工坊', route: '/studio', Icon: Sparkles },
  { label: 'API 连接', route: '/connections', Icon: Plug },
  { label: '系统设置', route: '/settings', Icon: Settings },
];

const EMPTY_CHARACTERS: readonly CharacterSummary[] = [];

/** Builds the live palette entries: routes, loaded characters and quick actions. */
export function usePaletteItems(open: boolean): PaletteItem[] {
  const charactersQuery = useCharacters({ enabled: open });
  const characters = charactersQuery.data ?? EMPTY_CHARACTERS;
  const createChat = useCreateChat();
  const theme = usePrefsStore((state) => state.theme);
  const toggleTheme = usePrefsStore((state) => state.toggleTheme);
  const allowStatusBarScripts = usePrefsStore((state) => state.allowStatusBarScripts);
  const setAllowStatusBarScripts = usePrefsStore((state) => state.setAllowStatusBarScripts);
  const nextTheme = theme === 'dark' ? 'light' : 'dark';

  const navigation: PaletteItem[] = NAV_ITEMS.map(({ label, route, Icon }) => ({
    id: `nav:${route}`,
    group: 'navigation',
    label,
    hint: `#${route}`,
    Icon,
    keywords: route,
    run: () => useUiStore.getState().setRoute(route),
  }));

  const characterItems: PaletteItem[] = characters.map((character) => ({
    id: `character:${character.name}`,
    group: 'characters',
    label: character.name,
    hint: characterSubtitle(character),
    keywords: character.tags.join(' '),
    Icon: UserRound,
    run: () => {
      useChatStore.getState().selectChat(character.name, null);
      useUiStore.getState().setRoute('/chat');
      toast.success(`已切换到 ${character.name}`);
    },
  }));

  const actions: PaletteItem[] = [
    {
      id: 'action:new-chat',
      group: 'actions',
      label: '新建对话',
      hint: '为当前角色创建新的聊天',
      Icon: Plus,
      keywords: 'new chat 新聊天',
      run: () => {
        const character = useChatStore.getState().activeCharacter;
        if (!character) {
          toast.info('请先选择一个角色');
          useUiStore.getState().setRoute('/characters');
          return;
        }
        void createChat
          .mutateAsync({ character })
          .then((result) => {
            useChatStore.getState().selectChat(character, result.file_name);
            useUiStore.getState().setRoute('/chat');
            toast.success('已新建对话');
          })
          .catch((error: unknown) => {
            toast.error('新建对话失败', { description: errorMessage(error) });
          });
      },
    },
    {
      id: 'action:theme',
      group: 'actions',
      label: `切换主题（切换到${nextTheme === 'light' ? '浅色' : '深色'}）`,
      hint: `当前：${theme === 'dark' ? '深色' : '浅色'}`,
      Icon: theme === 'dark' ? Sun : Moon,
      keywords: 'theme 主题 浅色 深色',
      run: () => {
        toggleTheme();
        toast.success(nextTheme === 'light' ? '已切换到浅色主题' : '已切换到深色主题');
      },
    },
    {
      id: 'action:statusbar-scripts',
      group: 'actions',
      label: `切换状态栏脚本（当前${allowStatusBarScripts ? '开启' : '关闭'}）`,
      hint: '运行状态栏 HTML 代码块中的脚本（酒馆助手兼容）',
      Icon: Terminal,
      keywords: 'statusbar 状态栏 脚本 scripts',
      run: () => {
        setAllowStatusBarScripts(!allowStatusBarScripts);
        toast.info(allowStatusBarScripts ? '状态栏脚本已关闭' : '状态栏脚本已开启');
      },
    },
    {
      id: 'action:legacy',
      group: 'actions',
      label: '打开旧版界面',
      hint: '/legacy',
      Icon: ExternalLink,
      keywords: 'legacy old 旧版',
      run: () => window.location.assign('/legacy'),
    },
  ];

  return [...navigation, ...characterItems, ...actions];
}
