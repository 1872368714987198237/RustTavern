/** Pure immutable member-list operations for the group editor. */

export function addMember(members: readonly string[], avatar: string): string[] {
  return members.includes(avatar) ? [...members] : [...members, avatar];
}

export function removeMember(members: readonly string[], avatar: string): string[] {
  return members.filter((item) => item !== avatar);
}

export function moveMember(members: readonly string[], index: number, delta: -1 | 1): string[] {
  const target = index + delta;
  if (index < 0 || index >= members.length || target < 0 || target >= members.length) {
    return [...members];
  }
  const next = [...members];
  const current = next[index];
  const swap = next[target];
  if (current === undefined || swap === undefined) return next;
  next[index] = swap;
  next[target] = current;
  return next;
}
