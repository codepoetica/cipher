// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SafeEntry, Settings } from "./types";

const mocks = vi.hoisted(() => ({ syncStatus: vi.fn() }));

vi.mock("$lib/api", () => ({ api: { syncStatus: mocks.syncStatus } }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));

vi.hoisted(() => {
  window.matchMedia = () => ({
    matches: false, media: "", onchange: null,
    addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {},
    dispatchEvent() { return false; },
  });
  // jsdom 无布局：给虚拟滚动一个非零视口，否则主列表渲染 0 项
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get() { return 800; } });
  Object.defineProperty(HTMLElement.prototype, "offsetHeight", { configurable: true, get() { return 100; } });
});

import MainContent from "./components/MainContent.svelte";

function safe(id: string, title: string, overrides: Partial<SafeEntry> = {}): SafeEntry {
  return {
    id, title, username: `${id}@example.com`, url: `https://${id}.example.com`, notes: "",
    entry_type: "login", created_at: 0, updated_at: 0, last_used_at: 0,
    password_changed_at: 0, deleted_at: null, favorite: false, categories: [], custom_fields: [],
    passkeys: [], password_history: [], has_totp: false,
    ...overrides,
  };
}

const settings: Settings = {
  theme: "dark", auto_lock_minutes: 5, clipboard_clear_seconds: 30, categories: [],
  password_rotation_days: 90, compact_list: false, hello_confirm: false, mfa_enabled: false,
  privacy_blur: false, proxy_url: "", capture_protect: false,
  clipboard_protect: false, blur_lock_seconds: 0,
  window_vibrancy: false,
  appearance_mode: "dark",
};

// 一条带密钥（算法/指纹元数据）、一条普通登录
const keyEntry = safe("k1", "服务器", {
  key: { format: "ssh", algo: "ssh-ed25519", fingerprint: "SHA256:AbCdEfGh12345678", public_key: "ssh-ed25519 AAAA", comment: "cipher" },
});
const plainEntry = safe("p1", "GitHub");

beforeEach(() => {
  vi.clearAllMocks();
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("IntersectionObserver", class { observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } });
  Object.defineProperty(Element.prototype, "animate", { configurable: true, value: () => ({ cancel() {} }) });
  mocks.syncStatus.mockResolvedValue({
    configured: false, phase: "normal", last_sync_at: 0,
    last_error: null, conflict_flag: false, remote_size: null,
  });
});

/** 类型/分类 chips 已并入 VaultToolbar 筛选抽屉（spec 2026-09-01）：点 chips 前先开抽屉。
    精确名「筛选」定位——条件行激活时「清除全部筛选」会与 /筛选/ 子串撞车 */
async function openFilters() {
  await fireEvent.click(screen.getByRole("button", { name: "筛选" }));
}

function renderContent(entries: SafeEntry[]) {
  return render(MainContent, {
    props: {
      settings,
      entries,
      reusedEntries: [],
      health: null,
      trash: [],
      categories: [],
      sortedCategories: [],
      viewModalsOpen: false,
      breachSkipped: 0,
      backupBanner: false,
      query: "",
      category: "全部",
      healthFilter: null,
      // Task 2 状态机：五个内容页布尔合并为单一 view（setup 适配，断言不变）
      view: "vault",
      onrefresh: async () => entries,
      onSearchInput: () => {},
      onSettingsUpdated: () => {},
      onOpenSettings: () => {},
      onOpenHelp: () => {},
      onLock: () => {},
      onViewEscape: () => {},
    },
  });
}

describe("类型筛选（密钥柜 Task 2：「密钥」匹配 entry.key 存在）", () => {
  it("type filter includes 密钥", async () => {
    renderContent([keyEntry, plainEntry]);
    await waitFor(() => expect(screen.getByText("GitHub")).toBeTruthy());
    await openFilters();

    // 类型 chips 出现「密钥」并带计数
    const chip = screen.getByRole("button", { name: /密钥/ });
    expect(chip.textContent).toContain("1");

    // 点击后仅剩 key 条目（对条目无歧义文案断言——「服务器」已是类型 chip 常驻文案）
    await fireEvent.click(chip);
    await waitFor(() => expect(screen.queryByText("GitHub")).toBeNull());
    expect(screen.getByText("k1@example.com")).toBeTruthy();

    // 再点取消回到全量（限定类型组：条件行已回显「移除筛选 密钥」，/密钥/ 子串会撞车）
    await fireEvent.click(within(screen.getByRole("group", { name: "类型" })).getByRole("button", { name: /密钥/ }));
    await waitFor(() => expect(screen.getByText("GitHub")).toBeTruthy());
  });

  it("无密钥条目时不出现「密钥」chip（不产生噪音）", async () => {
    renderContent([plainEntry]);
    await waitFor(() => expect(screen.getByText("GitHub")).toBeTruthy());
    await openFilters();
    expect(screen.queryByRole("button", { name: /密钥/ })).toBeNull();
  });

  it("清除全部筛选一并复位「密钥」（clearSearchConditions 漏 keyOnly 回归）", async () => {
    renderContent([keyEntry, plainEntry]);
    await waitFor(() => expect(screen.getByText("GitHub")).toBeTruthy());
    await openFilters();
    // 点「密钥」chip：列表只剩密钥条目，条件行回显「移除筛选 密钥」
    await fireEvent.click(within(screen.getByRole("group", { name: "类型" })).getByRole("button", { name: /密钥/ }));
    await waitFor(() => expect(screen.queryByText("GitHub")).toBeNull());
    expect(screen.getByRole("button", { name: "移除筛选 密钥" })).toBeTruthy();
    // 一键清空：chip 与 keyOnly 过滤同时消失（修复前密钥筛选残留）
    await fireEvent.click(screen.getByRole("button", { name: "清除全部筛选" }));
    expect(screen.queryByRole("button", { name: "移除筛选 密钥" })).toBeNull();
    await waitFor(() => expect(screen.getByText("GitHub")).toBeTruthy());
  });
});

describe("类型筛选七类 chips（条目模板库 Task 2）", () => {
  const cardEntry = safe("c1", "招行储蓄卡", { entry_type: "card" });

  it("type filter includes seven types", async () => {
    renderContent([plainEntry, cardEntry]);
    await waitFor(() => expect(screen.getByText("GitHub")).toBeTruthy());
    await openFilters();

    // 七类型 chips 集合断言（登录/安全笔记/银行卡/身份/服务器/数据库/WiFi）
    const labels = ["登录", "安全笔记", "银行卡", "身份", "服务器", "数据库", "WiFi"];
    for (const label of labels) {
      expect(screen.getByRole("button", { name: new RegExp(`^${label}`) })).toBeTruthy();
    }
    // 计数：登录桶含 ""/未知降级（1 条 login），银行卡 1 条
    expect(screen.getByRole("button", { name: /^登录/ }).textContent).toContain("1");
    expect(screen.getByRole("button", { name: /^银行卡/ }).textContent).toContain("1");

    // 点「银行卡」→ 仅剩卡条目
    await fireEvent.click(screen.getByRole("button", { name: /^银行卡/ }));
    await waitFor(() => expect(screen.queryByText("GitHub")).toBeNull());
    expect(screen.getAllByText("招行储蓄卡").length).toBeGreaterThan(0);

    // 再点取消 → 回到全量
    await fireEvent.click(screen.getByRole("button", { name: /^银行卡/ }));
    await waitFor(() => expect(screen.getByText("GitHub")).toBeTruthy());
  });

  it("server/database/wifi 各自计数归位，登录桶不再吸收三类（审查 I-1）", async () => {
    const serverEntry = safe("s1", "web-01", { entry_type: "server", username: "deploy@web-01" });
    const dbEntry = safe("d1", "pg-main", { entry_type: "database", username: "postgres@pg-main" });
    const wifiEntry = safe("w1", "office-net", { entry_type: "wifi", username: "office-ssid" });
    renderContent([plainEntry, serverEntry, dbEntry, wifiEntry]);
    await waitFor(() => expect(screen.getByText("GitHub")).toBeTruthy());
    await openFilters();

    // 计数各自归位：登录 1（仅 login/""/未知），服务器/数据库/WiFi 各 1——isLogin 对三类降级登录会把它们吸进登录桶
    expect(screen.getByRole("button", { name: /^登录/ }).textContent).toContain("1");
    expect(screen.getByRole("button", { name: /^服务器/ }).textContent).toContain("1");
    expect(screen.getByRole("button", { name: /^数据库/ }).textContent).toContain("1");
    expect(screen.getByRole("button", { name: /^WiFi/ }).textContent).toContain("1");

    // 点「服务器」→ 仅剩 server 条目
    await fireEvent.click(screen.getByRole("button", { name: /^服务器/ }));
    await waitFor(() => expect(screen.queryByText("GitHub")).toBeNull());
    expect(screen.getByText("deploy@web-01")).toBeTruthy();
    expect(screen.queryByText("postgres@pg-main")).toBeNull();

    // 点「登录」→ 仅剩 login 条目（server/database/wifi 不再混入登录桶）
    await fireEvent.click(screen.getByRole("button", { name: /^登录/ }));
    await waitFor(() => expect(screen.getByText("GitHub")).toBeTruthy());
    expect(screen.queryByText("deploy@web-01")).toBeNull();
  });
});
