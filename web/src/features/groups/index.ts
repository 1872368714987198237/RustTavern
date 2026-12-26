export { GroupsPanel } from './ui/GroupsPanel';
export type { GroupsPanelProps } from './ui/GroupsPanel';
export { GroupEditorModal } from './ui/GroupEditorModal';
export type { GroupEditorModalProps } from './ui/GroupEditorModal';
export { GroupCard } from './ui/GroupCard';
export type { GroupCardProps } from './ui/GroupCard';
export { GroupMemberEditor } from './ui/GroupMemberEditor';
export type { GroupMemberEditorProps } from './ui/GroupMemberEditor';

export { createGroup, deleteGroup, listGroups, updateGroup } from './api';

export {
  ACTIVATION_STRATEGIES,
  activationStrategyLabel,
  emptyGroupValue,
  groupEditorValueFrom,
  groupErrorMessage,
  groupUpsertBody,
  normalizeActivationStrategy,
  toGroupWithDescription,
} from './types';
export type {
  ActivationStrategy,
  ActivationStrategyOption,
  GroupCharacterOption,
  GroupEditorValue,
  GroupUpdateBody,
  GroupUpsertBody,
  GroupWithDescription,
} from './types';

export { addMember, moveMember, removeMember } from './lib/groupMembers';
