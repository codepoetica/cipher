// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { SafeEntry } from "$lib/types";
import RecentWorkspace from "$lib/components/entry/RecentWorkspace.svelte";
import { RECENT_WINDOW_SECONDS } from "$lib/recent-entries";

/** 固定时钟：相对时间与「最近 7 天」窗口判定完全确定 */
const NOW_MS = 1_800_000_000_000;
const NOW_SECONDS = Math.floor(NOW_MS / 1000);

function makeEntry(id: string, overrides: Partial<SafeEntry> = {}): SafeEntry {
  return {
    id,
    title: id,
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
    ...overrides,
  };
}

/** 带备注/自定义字段的条目（SafeEntry 本身不含密码明文，验证绝不回显掩码与额外字段） */
function sensitiveEntry(id: string, lastUsedAt: number): SafeEntry {
  return makeEntry(id, {
    notes: "机密备注 abc123",
    custom_fields: [{ label: "恢复码", value: "abcd-1234", field_type: "text" }],
    last_used_at: lastUsedAt,
  });
}

const onOpenHistory = vi.fn<() => void>();
const onOpenEntry = vi.fn<(entry: SafeEntry) => void>();

beforeEach(() => {
  vi.spyOn(Date, "now").mockReturnValue(NOW_MS);
  onOpenHistory.mockClear();
  onOpenEntry.mockClear();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe("RecentWorkspace", () => {
  it("renders the three most recent entries with safe metadata only", async () => {
    const recentEntry = makeEntry("gh", {
      title: "GitHub",
      username: "octocat@example.com",
      url: "https://github.com/octocat",
      last_used_at: NOW_SECONDS - 120,
    });
    const olderRecentEntry = makeEntry("nt", {
      title: "Notion",
      username: "",
      url: "https://notion.so",
      last_used_at: NOW_SECONDS - 3600,
    });
    const thirdRecentEntry = makeEntry("fg", {
      title: "Figma",
      username: "designer@example.com",
      url: "https://figma.com",
      last_used_at: NOW_SECONDS - 7200,
    });
    render(RecentWorkspace, { entries: [recentEntry, olderRecentEntry, thirdRecentEntry], onOpenHistory, onOpenEntry });

    expect(screen.getByRole("region", { name: "最近使用" })).toBeTruthy();
    expect(screen.getAllByRole("button", { name: /打开 .+ 条目/ })).toHaveLength(3);
    // 工作区内除「打开条目」外仅有唯一动作入口「查看全部最近使用」
    expect(screen.getAllByRole("button")).toHaveLength(4);
    expect(screen.getByText("最近 7 天")).toBeTruthy();
    // 相对时间来自 formatRelativeUseTime；用户名缺失时不渲染占位（Notion 无用户名）
    expect(screen.getByText("2 分钟前")).toBeTruthy();
    expect(screen.getByText("octocat@example.com")).toBeTruthy();
    // 条目按最近使用倒序：GitHub 在第一位
    const itemButtons = screen.getAllByRole("button", { name: /打开 .+ 条目/ });
    expect(itemButtons[0]?.getAttribute("aria-label")).toBe("打开 GitHub 条目");

    await fireEvent.click(screen.getByRole("button", { name: "查看全部最近使用" }));
    expect(onOpenHistory).toHaveBeenCalledOnce();
    await fireEvent.click(screen.getByRole("button", { name: "打开 GitHub 条目" }));
    expect(onOpenEntry).toHaveBeenCalledWith(recentEntry);
  });

  it("renders nothing when no entry was used in the last seven days", () => {
    const unusedEntry = makeEntry("cold", { last_used_at: 0 });
    render(RecentWorkspace, { entries: [unusedEntry], onOpenHistory, onOpenEntry });
    expect(screen.queryByRole("region", { name: "最近使用" })).toBeNull();
  });

  it("keeps an entry used exactly at the window edge and hides older ones", () => {
    render(RecentWorkspace, {
      entries: [
        sensitiveEntry("edge", NOW_SECONDS - RECENT_WINDOW_SECONDS),
        sensitiveEntry("stale", NOW_SECONDS - RECENT_WINDOW_SECONDS - 1),
      ],
      nowSeconds: NOW_SECONDS,
      onOpenHistory,
      onOpenEntry,
    });
    expect(screen.getAllByRole("button", { name: /打开 .+ 条目/ })).toHaveLength(1);
    expect(screen.getByRole("button", { name: "打开 edge 条目" })).toBeTruthy();
  });

  it("honours the parent-injected clock instead of Date.now", () => {
    const usedAt = NOW_SECONDS - 5;
    render(RecentWorkspace, {
      entries: [sensitiveEntry("clocky", usedAt)],
      nowSeconds: usedAt + 60,
      onOpenHistory,
      onOpenEntry,
    });
    // 注入时钟下是「1 分钟前」；若误用 Date.now 会显示「刚刚」
    expect(screen.getByText("1 分钟前")).toBeTruthy();
  });

  it("never renders masked secrets or extra per-entry actions", async () => {
    render(RecentWorkspace, {
      entries: [sensitiveEntry("vault", NOW_SECONDS - 30)],
      onOpenHistory,
      onOpenEntry,
    });
    // 紧凑工作区刻意只展示安全元数据：标题/用户名/时间，无密码掩码、无备注/自定义字段回显
    expect(document.body.textContent ?? "").not.toContain("••");
    expect(document.body.textContent ?? "").not.toContain("机密备注");
    expect(document.body.textContent ?? "").not.toContain("恢复码");
    // 唯一动作：查看全部 + 打开条目
    expect(screen.getAllByRole("button")).toHaveLength(2);
    await fireEvent.click(screen.getByRole("button", { name: "打开 vault 条目" }));
    expect(onOpenEntry).toHaveBeenCalledTimes(1);
  });
});
