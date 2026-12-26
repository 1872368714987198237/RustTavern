import { twMerge } from 'tailwind-merge';

export type ClassValue = string | false | null | undefined;

/** Joins class names and resolves Tailwind conflicts, so a caller's `className` wins. */
export function cn(...parts: ClassValue[]): string {
  return twMerge(parts.filter(Boolean).join(' '));
}
