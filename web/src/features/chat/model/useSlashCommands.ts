import { useQuery } from '@tanstack/react-query';
import { listSlashCommands } from '../api';

export const slashKeys = {
  all: ['slash'] as const,
  commands: () => [...slashKeys.all, 'commands'] as const,
};

export interface UseSlashCommandsOptions {
  /** Fetch only while the popover is relevant (e.g. the draft starts with `/`). */
  enabled?: boolean;
}

/** `GET /api/v1/slash/commands` catalog; cached for five minutes. */
export function useSlashCommands(options: UseSlashCommandsOptions = {}) {
  return useQuery({
    queryKey: slashKeys.commands(),
    queryFn: ({ signal }) => listSlashCommands(signal),
    select: (response) => response.commands,
    staleTime: 5 * 60_000,
    enabled: options.enabled ?? true,
  });
}
