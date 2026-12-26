/** `toastr` compatibility bridge onto the host's toast store. */

import { toast, useToastStore } from '@/shared/model/uiStore';

type ToastrMethod = (message: string, title?: string) => number;

function bridge(kind: 'info' | 'success' | 'warning' | 'error'): ToastrMethod {
  return (message: string, title?: string): number => {
    const text = typeof message === 'string' ? message : String(message);
    const heading = typeof title === 'string' && title.length > 0 ? title : text;
    const description = heading === text ? undefined : text;
    return toast[kind](heading, description === undefined ? undefined : { description });
  };
}

export const toastr = {
  info: bridge('info'),
  success: bridge('success'),
  warning: bridge('warning'),
  error: bridge('error'),
  clear(): void {
    useToastStore.setState({ toasts: [] });
  },
};
