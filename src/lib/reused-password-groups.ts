import type { SafeEntry } from "./types";

export interface ReusedPasswordGroup {
  key: string;
  entries: SafeEntry[];
}

export function buildReusedPasswordGroups(
  groupIds: string[][],
  entries: SafeEntry[],
): ReusedPasswordGroup[] {
  const byId = new Map(entries.map((entry) => [entry.id, entry]));

  return groupIds
    .map((ids) => {
      const uniqueIds = [...new Set(ids)];
      const members = uniqueIds
        .map((id) => byId.get(id))
        .filter((entry): entry is SafeEntry => entry !== undefined);
      const key = members.map((entry) => entry.id).sort()[0] ?? "";
      return { key, entries: members };
    })
    .filter((group) => group.entries.length >= 2)
    .sort((a, b) => b.entries.length - a.entries.length || a.key.localeCompare(b.key));
}

export function countReusedEntries(groups: ReusedPasswordGroup[]): number {
  return new Set(groups.flatMap((group) => group.entries.map((entry) => entry.id))).size;
}
