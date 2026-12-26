import { describe, expect, it } from "vitest";
import type { SafeEntry } from "./types";
import { buildReusedPasswordGroups, countReusedEntries } from "./reused-password-groups";

function safe(id: string, title = id): SafeEntry {
  return {
    id,
    title,
    username: `${id}@example.com`,
    url: `https://${id}.example.com`,
    notes: "",
    entry_type: "login",
    created_at: 0,
    updated_at: 0,
    last_used_at: 0,
    password_changed_at: 0,
    deleted_at: null,
    favorite: false,
    categories: [],
    custom_fields: [],
    passkeys: [],
    password_history: [],
    has_totp: false,
  };
}

describe("buildReusedPasswordGroups", () => {
  it("joins IDs, removes duplicate IDs, and drops missing or singleton groups", () => {
    const entries = [safe("a"), safe("b"), safe("c")];
    const result = buildReusedPasswordGroups(
      [["a", "b", "b", "missing"], ["c", "missing"], ["missing-1", "missing-2"]],
      entries,
    );

    expect(result).toEqual([{ key: "a", entries: [entries[0], entries[1]] }]);
  });

  it("sorts by valid member count descending and smallest ID ascending on ties", () => {
    const entries = [safe("z"), safe("y"), safe("d"), safe("c"), safe("b"), safe("a")];
    const result = buildReusedPasswordGroups(
      [["z", "y"], ["d", "c", "b"], ["b", "a"]],
      entries,
    );

    expect(result.map((group) => [group.key, group.entries.length])).toEqual([
      ["b", 3],
      ["a", 2],
      ["y", 2],
    ]);
  });

  it("counts unique involved entries across displayed groups", () => {
    const entries = [safe("a"), safe("b"), safe("c")];
    const groups = buildReusedPasswordGroups([["a", "b"], ["b", "c"]], entries);
    expect(countReusedEntries(groups)).toBe(3);
  });
});
