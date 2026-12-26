import { expect, it } from "vitest";
import { RECENT_WINDOW_SECONDS, formatRelativeUseTime, selectRecentEntries } from "./recent-entries";
import type { SafeEntry } from "./types";

function entry(id: string, last_used_at: number): SafeEntry {
  return {
    id, title: id, username: `${id}@example.com`, url: `https://${id}.example.com`, notes: "",
    entry_type: "login", created_at: 0, updated_at: 0, last_used_at,
    password_changed_at: 0, deleted_at: null, favorite: false, categories: [], custom_fields: [],
    passkeys: [], password_history: [], has_totp: false,
  };
}

it("returns at most three used entries from the last seven days, newest first", () => {
  const now = 1_000_000;
  const recent = selectRecentEntries([
    entry("old", now - RECENT_WINDOW_SECONDS - 1),
    entry("never", 0), entry("older", now - 90), entry("newer", now - 30), entry("middle", now - 60), entry("fourth", now - 120),
  ], now);
  expect(recent.map((item) => item.id)).toEqual(["newer", "middle", "older"]);
});

it("formats recent-use time without exposing secret fields", () => {
  expect(formatRelativeUseTime(999_970, 1_000_000)).toBe("刚刚");
  expect(formatRelativeUseTime(999_880, 1_000_000)).toBe("2 分钟前");
  expect(formatRelativeUseTime(996_400, 1_000_000)).toBe("1 小时前");
});
