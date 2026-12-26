/**
 * Pure helpers for the composer's slash-command autocomplete: trigger
 * detection, fuzzy filtering, usage text and token replacement.
 */
import type { CommandSpec } from '@/generated';

export interface SlashTrigger {
  /** Text typed after `/` up to the caret. */
  query: string;
}

/**
 * Active only while the draft begins with `/` and the caret stays on that
 * first line with no whitespace after the command token.
 */
export function slashTrigger(value: string, cursor = value.length): SlashTrigger | null {
  if (!value.startsWith('/')) return null;
  const caret = Math.max(0, Math.min(cursor, value.length));
  if (caret < 1) return null;
  const before = value.slice(0, caret);
  if (before.includes('\n')) return null;
  const query = before.slice(1);
  if (/\s/.test(query)) return null;
  return { query };
}

function isSubsequence(needle: string, haystack: string): boolean {
  let index = 0;
  for (const char of haystack) {
    if (char === needle[index]) index += 1;
    if (index === needle.length) return true;
  }
  return needle.length === 0;
}

function matchScore(command: CommandSpec, needle: string): number {
  const name = command.name.toLocaleLowerCase();
  const aliases = (command.aliases ?? []).map((alias) => alias.toLocaleLowerCase());
  const help = command.help.toLocaleLowerCase();
  if (name === needle) return 0;
  if (name.startsWith(needle)) return 1;
  if (aliases.some((alias) => alias === needle)) return 2;
  if (aliases.some((alias) => alias.startsWith(needle))) return 3;
  if (name.includes(needle)) return 4;
  if (aliases.some((alias) => alias.includes(needle))) return 5;
  if (help.includes(needle)) return 6;
  if (isSubsequence(needle, name)) return 7;
  return -1;
}

/** Filter by prefix or substring on name, aliases and help, keeping catalog order on ties. */
export function filterSlashCommands(
  commands: readonly CommandSpec[],
  query: string,
): CommandSpec[] {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return [...commands];
  const scored: { command: CommandSpec; score: number; index: number }[] = [];
  commands.forEach((command, index) => {
    const score = matchScore(command, needle);
    if (score >= 0) scored.push({ command, score, index });
  });
  scored.sort((a, b) => a.score - b.score || a.index - b.index);
  return scored.map(({ command }) => command);
}

/** Argument part of a command signature, e.g. `[id]` or `<text>`. */
export function commandArgs(command: CommandSpec): string {
  const parts: string[] = [];
  const unnamed = command.unnamed;
  if (unnamed) parts.push(unnamed.required ? `<${unnamed.name}>` : `[${unnamed.name}]`);
  for (const named of command.named ?? []) {
    if (named.required) parts.push(`${named.name}=<${named.name}>`);
  }
  return parts.join(' ');
}

/** Full usage line: `/<name>` plus required/optional argument placeholders. */
export function commandUsage(command: CommandSpec): string {
  const args = commandArgs(command);
  return args ? `/${command.name} ${args}` : `/${command.name}`;
}

export interface SlashCompletionResult {
  value: string;
  cursor: number;
}

/**
 * Replaces the leading command token with `/<name> ` and keeps any argument
 * text after it, consuming one existing space to avoid a double gap.
 */
export function completeSlash(value: string, name: string): SlashCompletionResult {
  const whitespace = value.search(/\s/);
  const tokenEnd = whitespace === -1 ? value.length : whitespace;
  const rest = value.slice(tokenEnd);
  if (rest.startsWith(' ')) {
    return { value: `/${name} ${rest.slice(1)}`, cursor: name.length + 2 };
  }
  const insertion = `/${name} `;
  return { value: `${insertion}${rest}`, cursor: insertion.length };
}
