import { toast } from '@/shared/model/uiStore';

/** Report a background/async failure through the host's toast channel. */
export function notifyError(title: string, error: unknown): void {
  const description = error instanceof Error ? error.message : String(error);
  toast.error(title, { description });
}
