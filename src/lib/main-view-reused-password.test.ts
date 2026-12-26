// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Entry, HealthReport, SafeEntry, Settings } from "./types";

const mocks = vi.hoisted(() => ({
  listen: vi.fn(), searchEntries: vi.fn(), countDuplicateGroups: vi.fn(),
  getCategories: vi.fn(), healthReport: vi.fn(), trashList: vi.fn(), backupHint: vi.fn(),
  listEntries: vi.fn(), getPwnedIds: vi.fn(), getTotpCode: vi.fn(), entryHistory: vi.fn(),
  // NAS 同步横幅（MainContent 挂载期探测一次）
  syncStatus: vi.fn(),
}));

vi.hoisted(() => {
  window.matchMedia = () => ({
    matches: false,
    media: "",
    onchange: null,
    addListener() {},
    removeListener() {},
    addEventListener() {},
    removeEventListener() {},
    dispatchEvent() { return false; },
  });
});

vi.mock("@tauri-apps/api/event", () => ({ listen: mocks.listen }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("$lib/api", () => ({
  api: {
    searchEntries: mocks.searchEntries,
    countDuplicateGroups: mocks.countDuplicateGroups,
    getCategories: mocks.getCategories,
    healthReport: mocks.healthReport,
    trashList: mocks.trashList,
    backupHint: mocks.backupHint,
    listEntries: mocks.listEntries,
    getPwnedIds: mocks.getPwnedIds,
    getTotpCode: mocks.getTotpCode,
    entryHistory: mocks.entryHistory,
    syncStatus: mocks.syncStatus,
  },
}));

import MainView from "./components/MainView.svelte";

function safe(id: string, title: string): SafeEntry {
  return {
    id, title, username: `${id}@example.com`, url: `https://${id}.example.com`, notes: "",
    entry_type: "login", created_at: 0, updated_at: 0, last_used_at: 0,
    password_changed_at: 0, deleted_at: null, favorite: false, categories: [], custom_fields: [],
    passkeys: [], password_history: [], has_totp: false,
  };
}

function full(entry: SafeEntry, password: string): Entry {
  return { ...entry, password, totp_secret: null, deleted_at: null, custom_fields: [] };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => (resolve = done));
  return { promise, resolve };
}

const entries = [safe("a", "GitHub"), safe("b", "GitLab"), safe("c", "Notion"), safe("d", "Slack")];
const report: HealthReport = {
  weak: [], reused: [["a", "b"], ["c", "d"]], expired: [], similar: [], stale: [],
  pwned: [], score: 100, no2fa: [], phishing: [], insecure_http: [],
};
const settings: Settings = {
  theme: "dark", auto_lock_minutes: 5, clipboard_clear_seconds: 30, categories: [],
  password_rotation_days: 90, compact_list: false, hello_confirm: false, mfa_enabled: false,
  privacy_blur: false, proxy_url: "", capture_protect: false,
  clipboard_protect: false, blur_lock_seconds: 0,
  window_vibrancy: false,
  appearance_mode: "dark",
};

beforeEach(() => {
  vi.clearAllMocks();
  // 收敛式侧栏（spec 2026-09-01）把 安全工具 折叠状态持久化在 localStorage；
  // 逐用例清空，保证每个用例都从「默认折叠」开始（与 Sidebar.test.ts 的隔离方式一致）
  localStorage.clear();
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  Object.defineProperty(Element.prototype, "animate", { configurable: true, value: () => ({ cancel() {} }) });
  mocks.listen.mockResolvedValue(vi.fn());
  mocks.searchEntries.mockResolvedValue(entries);
  mocks.countDuplicateGroups.mockResolvedValue(1);
  mocks.getCategories.mockResolvedValue([]);
  mocks.healthReport.mockResolvedValue(structuredClone(report));
  mocks.trashList.mockResolvedValue([]);
  mocks.backupHint.mockResolvedValue(false);
  mocks.listEntries.mockResolvedValue(entries.map((entry, index) => full(entry, index < 2 ? "shared-one" : "shared-two")));
  mocks.getPwnedIds.mockResolvedValue([]);
  mocks.getTotpCode.mockRejectedValue(new Error("no totp"));
  mocks.syncStatus.mockResolvedValue({
    configured: false, phase: "normal", last_sync_at: 0,
    last_error: null, conflict_flag: false, remote_size: null,
  });
  mocks.entryHistory.mockResolvedValue([]);
});

function mainViewProps(openHealthFromPet = 0) {
  return {
    settings, onLock: vi.fn(), onAppearanceChange: vi.fn(), onToggleTheme: vi.fn(), onSettingsUpdated: vi.fn(),
    openHealthFromPet,
  };
}

function renderMainView() {
  return render(MainView, mainViewProps());
}

/** 安全工具组默认折叠：先展开，重复密码/重复卡片 子项才渲染进 DOM（spec 2026-09-01 收敛式侧栏 setup 适配） */
async function expandTools() {
  await fireEvent.click(screen.getByRole("button", { name: /安全工具/ }));
}

describe("MainView reused-password navigation", () => {
  it("shows distinct duplicate-card and repeated-password entries with a group-count badge", async () => {
    renderMainView();
    await expandTools();
    const duplicateCards = await screen.findByRole("button", { name: /重复卡片/ });
    const reusedPasswords = screen.getByRole("button", { name: /重复密码/ });
    expect(duplicateCards).toBeTruthy();
    await waitFor(() => expect(reusedPasswords.textContent).toContain("2"));
  });

  it("opens the expanded repeated-password page and returns to the vault", async () => {
    renderMainView();
    await expandTools();
    await fireEvent.click(await screen.findByRole("button", { name: /重复密码/ }));
    expect(await screen.findByRole("heading", { name: "重复密码" })).toBeTruthy();
    expect(screen.getByRole("button", { name: /GitHub/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /Slack/ })).toBeTruthy();
    expect(screen.getAllByText("••••••")).toHaveLength(2);

    await fireEvent.click(screen.getByRole("button", { name: "我的密码" }));
    await waitFor(() => expect(screen.queryByRole("heading", { name: "重复密码" })).toBeNull());
  });

  it("closes the mobile drawer when selecting repeated passwords", async () => {
    renderMainView();
    await expandTools();
    await fireEvent.click(screen.getByRole("button", { name: "打开导航" }));
    const sidebar = screen.getByRole("complementary");
    expect(sidebar.classList.contains("open")).toBe(true);
    await fireEvent.click(await screen.findByRole("button", { name: /重复密码/ }));
    expect(sidebar.classList.contains("open")).toBe(false);
  });

  it("keeps repeated passwords selected when a slower health request resolves", async () => {
    renderMainView();
    await expandTools();
    const reusedPasswords = await screen.findByRole("button", { name: /重复密码/ });
    await waitFor(() => expect(reusedPasswords.textContent).toContain("2"));
    const delayedHealth = deferred<HealthReport>();
    mocks.healthReport.mockImplementationOnce(() => delayedHealth.promise);

    await fireEvent.click(screen.getByRole("button", { name: /健康报告/ }));
    await fireEvent.click(reusedPasswords);
    expect(await screen.findByRole("heading", { name: "重复密码" })).toBeTruthy();

    delayedHealth.resolve(structuredClone(report));
    await new Promise((done) => setTimeout(done));
    expect(reusedPasswords.getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("button", { name: /健康报告/ }).getAttribute("aria-current")).toBeNull();
  });

  it("returns to the vault when health refresh fails without a cached report", async () => {
    mocks.healthReport.mockRejectedValue(new Error("health unavailable"));
    renderMainView();
    await waitFor(() => expect(mocks.healthReport).toHaveBeenCalledTimes(1));

    const healthButton = screen.getByRole("button", { name: /健康报告/ });
    await fireEvent.click(healthButton);
    await waitFor(() => expect(mocks.healthReport).toHaveBeenCalledTimes(2));

    expect(healthButton.getAttribute("aria-current")).toBeNull();
    expect(screen.getByRole("button", { name: "我的密码" }).getAttribute("aria-current")).toBe("page");
  });

  it("switches from repeated passwords to health when the pet requests health", async () => {
    const view = renderMainView();
    await expandTools();
    const reusedPasswords = await screen.findByRole("button", { name: /重复密码/ });
    await fireEvent.click(reusedPasswords);
    expect(reusedPasswords.getAttribute("aria-current")).toBe("page");

    await view.rerender(mainViewProps(1));

    expect(screen.getByRole("button", { name: /健康报告/ }).getAttribute("aria-current")).toBe("page");
    expect(reusedPasswords.getAttribute("aria-current")).toBeNull();
  });

  it("opens the existing entry detail flow from a repeated-password member", async () => {
    renderMainView();
    await expandTools();
    await fireEvent.click(await screen.findByRole("button", { name: /重复密码/ }));
    await fireEvent.click(await screen.findByRole("button", { name: /GitHub/ }));
    expect(await screen.findByRole("heading", { name: "GitHub" })).toBeTruthy();
  });

  it("keeps duplicate cards wired to the existing merge dialog", async () => {
    renderMainView();
    await expandTools();
    await fireEvent.click(await screen.findByRole("button", { name: /重复卡片/ }));
    expect(await screen.findByRole("heading", { name: "重复项" })).toBeTruthy();
  });
});
