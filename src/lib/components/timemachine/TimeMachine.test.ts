// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SnapshotBrowseView, SnapshotMetaView } from "$lib/types";

const mocks = vi.hoisted(() => ({
  snapshotList: vi.fn(),
  snapshotBrowse: vi.fn(),
  snapshotCheckConflict: vi.fn(),
  snapshotRestoreEntry: vi.fn(),
  snapshotCreateManual: vi.fn(),
}));

vi.hoisted(() => {
  window.matchMedia = () => ({
    matches: false, media: "", onchange: null,
    addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {},
    dispatchEvent() { return false; },
  });
  Element.prototype.animate = (() => ({
    finished: Promise.resolve(), cancel() {}, commitStyles() {},
  })) as unknown as typeof Element.prototype.animate;
});

// api 对象整体 mock（照 main-view-search 模式，不展开真实 api）
vi.mock("$lib/api", () => ({ api: mocks }));

import TimeMachine from "./TimeMachine.svelte";

const NOW = Math.floor(Date.now() / 1000);
const snapshots: SnapshotMetaView[] = [
  { name: "backup-20260101.enc", kind: "auto", mtime: NOW - 86400, size: 2048, readable: true },
  { name: "snapshot-manual-1767225600.enc", kind: "manual", mtime: NOW - 3600, size: 4096, readable: true },
  { name: "backup-20201231.enc", kind: "auto", mtime: NOW - 60, size: 512, readable: false },
];
const browse: SnapshotBrowseView = {
  date_label: "2026-01-01",
  entries: [
    { id: "e1", title: "GitHub", username: "octocat@example.com", category: "开发", updated_at: 1767225600 },
    { id: "e2", title: "GitLab", username: "doggo@example.com", category: "", updated_at: 1767140000 },
  ],
};

function renderTimeMachine(onclose = vi.fn()) {
  return render(TimeMachine, { onclose });
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.snapshotList.mockResolvedValue(structuredClone(snapshots));
  mocks.snapshotBrowse.mockResolvedValue(structuredClone(browse));
  mocks.snapshotCheckConflict.mockResolvedValue({ exists: false, same_username: false });
  mocks.snapshotRestoreEntry.mockResolvedValue({ action: "added" });
  mocks.snapshotCreateManual.mockResolvedValue({ name: "snapshot-manual-1790000000.enc" });
});

describe("TimeMachine（全库时间机器，plan Task 3）", () => {
  it("renders snapshot list with badges and disabled unreadable", async () => {
    renderTimeMachine();
    const region = await screen.findByRole("region", { name: "时间机器" });
    // 来源徽标：auto / manual
    expect(region.textContent).toContain("自动");
    expect(region.textContent).toContain("手动");
    // 可读快照为可用按钮；不可读快照禁用（灰条），带「不可读」标记
    const readable = screen.getByRole("button", { name: /浏览快照 backup-20260101\.enc/ });
    expect((readable as HTMLButtonElement).disabled).toBe(false);
    const unreadable = screen.getByRole("button", { name: /backup-20201231\.enc/ });
    expect((unreadable as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText("不可读")).toBeTruthy();
  });

  it("browse shows masked entry rows without reveal or copy", async () => {
    renderTimeMachine();
    await fireEvent.click(await screen.findByRole("button", { name: /浏览快照 backup-20260101\.enc/ }));
    await waitFor(() => expect(mocks.snapshotBrowse).toHaveBeenCalledWith("backup-20260101.enc"));
    // 日期标签（与首条目的 updated_at 同日，可能多处出现）
    expect((await screen.findAllByText("2026-01-01")).length).toBeGreaterThan(0);
    // 条目行：仅标题/用户名等非敏感瘦身字段
    expect(screen.getByText("GitHub")).toBeTruthy();
    expect(screen.getByText("octocat@example.com")).toBeTruthy();
    // 快照浏览纯只读：任何按钮都不含「复制」「显示」类动作（恢复是唯一写操作）
    const names = screen
      .getAllByRole("button")
      .map((b) => `${b.getAttribute("aria-label") ?? ""} ${b.textContent ?? ""}`);
    expect(names.join("|")).not.toMatch(/复制|显示/);
  });

  it("restore with conflict offers replace/copy/cancel", async () => {
    mocks.snapshotCheckConflict.mockResolvedValue({ exists: true, same_username: true });
    renderTimeMachine();
    await fireEvent.click(await screen.findByRole("button", { name: /浏览快照 backup-20260101\.enc/ }));
    await fireEvent.click(await screen.findByRole("button", { name: "恢复 GitHub" }));
    await waitFor(() =>
      expect(mocks.snapshotCheckConflict).toHaveBeenCalledWith("backup-20260101.enc", "e1"));
    // 冲突 → 三选弹层
    expect(await screen.findByRole("button", { name: "替换现有条目" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "存为副本" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "取消" })).toBeTruthy();

    // 存为副本 → copy 模式恢复；toast 带条目标题（恢复条目沉底，靠搜索找回）
    await fireEvent.click(screen.getByRole("button", { name: "存为副本" }));
    await waitFor(() =>
      expect(mocks.snapshotRestoreEntry).toHaveBeenCalledWith("backup-20260101.enc", "e1", "copy"));
    expect((await screen.findByRole("status")).textContent).toContain("GitHub");

    // 替换 → replace 模式
    mocks.snapshotRestoreEntry.mockClear();
    await fireEvent.click(screen.getByRole("button", { name: "恢复 GitHub" }));
    await fireEvent.click(await screen.findByRole("button", { name: "替换现有条目" }));
    await waitFor(() =>
      expect(mocks.snapshotRestoreEntry).toHaveBeenCalledWith("backup-20260101.enc", "e1", "replace"));

    // 取消 → 关弹层，不发生恢复
    mocks.snapshotRestoreEntry.mockClear();
    await fireEvent.click(screen.getByRole("button", { name: "恢复 GitHub" }));
    await fireEvent.click(await screen.findByRole("button", { name: "取消" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "存为副本" })).toBeNull());
    expect(mocks.snapshotRestoreEntry).not.toHaveBeenCalled();
  });

  it("no conflict restores directly in copy mode without the choice dialog", async () => {
    mocks.snapshotCheckConflict.mockResolvedValue({ exists: false, same_username: false });
    renderTimeMachine();
    await fireEvent.click(await screen.findByRole("button", { name: /浏览快照 backup-20260101\.enc/ }));
    await fireEvent.click(await screen.findByRole("button", { name: "恢复 GitHub" }));
    await waitFor(() =>
      expect(mocks.snapshotRestoreEntry).toHaveBeenCalledWith("backup-20260101.enc", "e1", "copy"));
    expect(screen.queryByRole("button", { name: "存为副本" })).toBeNull();
    expect((await screen.findByRole("status")).textContent).toContain("GitHub");
  });

  it("create manual snapshot refreshes list and browses it", async () => {
    // 创建后的列表刷新会带回新快照
    mocks.snapshotList
      .mockResolvedValueOnce(structuredClone(snapshots))
      .mockResolvedValueOnce([
        ...structuredClone(snapshots),
        { name: "snapshot-manual-1790000000.enc", kind: "manual", mtime: NOW, size: 4096, readable: true },
      ]);
    renderTimeMachine();
    await screen.findByRole("region", { name: "时间机器" });
    expect(mocks.snapshotList).toHaveBeenCalledTimes(1);
    await fireEvent.click(screen.getByRole("button", { name: /立即快照/ }));
    await waitFor(() => expect(mocks.snapshotCreateManual).toHaveBeenCalled());
    // 列表刷新 + 新快照选中并立即浏览
    await waitFor(() => expect(mocks.snapshotList).toHaveBeenCalledTimes(2));
    expect(await screen.findByRole("button", { name: /snapshot-manual-1790000000\.enc/ })).toBeTruthy();
    await waitFor(() => expect(mocks.snapshotBrowse).toHaveBeenCalledWith("snapshot-manual-1790000000.enc"));
  });

  it("restore failure shows an inline error", async () => {
    mocks.snapshotCheckConflict.mockResolvedValue({ exists: false, same_username: false });
    mocks.snapshotRestoreEntry.mockRejectedValue("保险库已锁定");
    renderTimeMachine();
    await fireEvent.click(await screen.findByRole("button", { name: /浏览快照 backup-20260101\.enc/ }));
    await fireEvent.click(await screen.findByRole("button", { name: "恢复 GitHub" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.queryByRole("status")).toBeNull();
  });
});
