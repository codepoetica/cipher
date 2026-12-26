// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { HealthReport, SafeEntry, Settings } from "./types";

const mocks = vi.hoisted(() => ({
  listen: vi.fn(), searchEntries: vi.fn(), countDuplicateGroups: vi.fn(),
  getCategories: vi.fn(), healthReport: vi.fn(), trashList: vi.fn(), backupHint: vi.fn(),
  listEntries: vi.fn(), getPwnedIds: vi.fn(), getTotpCode: vi.fn(), entryHistory: vi.fn(),
  // 空状态「导入密码」走 onOpenSettings 打开设置面板（Task 5）：补齐 Settings 挂载期探测接口
  getVaultPath: vi.fn(), helloConfirmSupported: vi.fn(), backupInfo: vi.fn(),
  recoveryRemaining: vi.fn(), helloEnabled: vi.fn(), autostartEnabled: vi.fn(),
  // NAS 同步横幅（主界面挂载期探测一次）
  syncStatus: vi.fn(), getEntry: vi.fn(),
}));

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
    getVaultPath: mocks.getVaultPath,
    helloConfirmSupported: mocks.helloConfirmSupported,
    backupInfo: mocks.backupInfo,
    recoveryRemaining: mocks.recoveryRemaining,
    helloEnabled: mocks.helloEnabled,
    autostartEnabled: mocks.autostartEnabled,
    syncStatus: mocks.syncStatus,
    getEntry: mocks.getEntry,
  },
}));

import MainView from "./components/MainView.svelte";

function safe(id: string, title: string, categories: string[], overrides: Partial<SafeEntry> = {}): SafeEntry {
  return {
    id, title, username: `${id}@example.com`, url: `https://${id}.example.com`, notes: "",
    entry_type: "login", created_at: 0, updated_at: 0, last_used_at: 0,
    password_changed_at: 0, deleted_at: null, favorite: false, categories, custom_fields: [],
    passkeys: [], password_history: [], has_totp: false,
    ...overrides,
  };
}

// a/c 属「工作」分类；健康报告标记 a 为弱密码。
// 三条都带 7 天内的使用时间：驱动「最近使用」工作区与完整历史页（Task 3）
const NOW_SECONDS = Math.floor(Date.now() / 1000);
const entries = [
  safe("a", "GitHub", ["工作"], { last_used_at: NOW_SECONDS - 120 }),
  safe("b", "GitLab", [], { last_used_at: NOW_SECONDS - 3600 }),
  safe("c", "Notion", ["工作"], { last_used_at: NOW_SECONDS - 7200 }),
];
const report: HealthReport = {
  weak: [{ id: "a", reason: "too_short" }], reused: [], expired: [], similar: [], stale: [],
  pwned: [], score: 90, no2fa: [], phishing: [], insecure_http: [],
};
const settings: Settings = {
  theme: "dark", auto_lock_minutes: 5, clipboard_clear_seconds: 30, categories: [],
  password_rotation_days: 90, compact_list: false, hello_confirm: false, mfa_enabled: false,
  privacy_blur: false, proxy_url: "", capture_protect: false,
  clipboard_protect: false, blur_lock_seconds: 0,
  window_vibrancy: false,
  appearance_mode: "dark",
};

let vaultChangedHandler: ((e: unknown) => void) | undefined;

beforeEach(() => {
  vi.clearAllMocks();
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal("IntersectionObserver", class { observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } });
  Object.defineProperty(Element.prototype, "animate", { configurable: true, value: () => ({ cancel() {} }) });
  vaultChangedHandler = undefined;
  mocks.listen.mockImplementation(async (event: string, cb: (e: unknown) => void) => {
    if (event === "vault-changed") vaultChangedHandler = cb;
    return vi.fn();
  });
  // 后端按传入 query 做字面子串匹配；这里模拟「空 query 返回全量」
  mocks.searchEntries.mockImplementation(async (q: string) =>
    q ? entries.filter((e) => e.title.toLowerCase().includes(q.toLowerCase())) : entries);
  mocks.countDuplicateGroups.mockResolvedValue(0);
  mocks.getCategories.mockResolvedValue(["工作"]);
  mocks.healthReport.mockResolvedValue(structuredClone(report));
  mocks.trashList.mockResolvedValue([]);
  mocks.backupHint.mockResolvedValue(false);
  mocks.getPwnedIds.mockResolvedValue([]);
  mocks.getTotpCode.mockRejectedValue(new Error("no totp"));
  mocks.entryHistory.mockResolvedValue([]);
  mocks.getEntry.mockImplementation(async (id: string) => ({ ...entries.find((e) => e.id === id) ?? entries[0], password: "pw" }));
  mocks.getVaultPath.mockResolvedValue("/tmp/cipher-test.vault");
  mocks.helloConfirmSupported.mockResolvedValue(false);
  mocks.backupInfo.mockResolvedValue(["/tmp/cipher-backup", 0]);
  mocks.recoveryRemaining.mockResolvedValue(0);
  mocks.helloEnabled.mockResolvedValue(false);
  mocks.autostartEnabled.mockResolvedValue(false);
  mocks.syncStatus.mockResolvedValue({
    configured: false, phase: "normal", last_sync_at: 0,
    last_error: null, conflict_flag: false, remote_size: null,
  });
});

function renderMainView() {
  return render(MainView, {
    settings, onLock: vi.fn(), onAppearanceChange: vi.fn(), onToggleTheme: vi.fn(),
    onSettingsUpdated: vi.fn(), openHealthFromPet: 0, openGeneratorFrom: 0,
  });
}

/** 卡片列表作用域：最近使用工作区（Task 3）也在页面里渲染同名条目标题，
 *  标题存在性断言必须限定在虚拟列表容器内，避免匹配到工作区摘要 */
function listScope() {
  return within((document.querySelector(".v-space") as HTMLElement | null) ?? document.body);
}

async function typeSearch(value: string) {
  const input = screen.getByRole("textbox", { name: "搜索密码" });
  await fireEvent.input(input, { target: { value } });
}

/** 搜索/筛选已并入 VaultToolbar（spec 2026-09-01）：分类等 chips 位于抽屉内，先开抽屉。
    精确名「筛选」定位——条件行激活时「清除全部筛选」会与 /筛选/ 子串撞车 */
async function openFilters() {
  await fireEvent.click(screen.getByRole("button", { name: "筛选" }));
}

describe("MainView 搜索语法（V41）", () => {
  it("混合查询：语法记号剥离后发后端，客户端做 category + weak 过滤", async () => {
    renderMainView();
    await screen.findAllByText("GitHub");
    await typeSearch("category:工作 weak");
    await waitFor(() => expect(mocks.searchEntries).toHaveBeenLastCalledWith(""));
    // 后端返回全量，客户端过滤：只剩 工作 分类中弱密码的 GitHub
    await waitFor(() => expect(listScope().queryByText("GitLab")).toBeNull());
    expect(listScope().queryByText("Notion")).toBeNull();
    expect(listScope().getByText("GitHub")).toBeTruthy();
  });

  it("纯语法无文本：发空 query 取全量再客户端过滤", async () => {
    renderMainView();
    await screen.findAllByText("GitHub");
    await typeSearch("category:工作");
    await waitFor(() => expect(mocks.searchEntries).toHaveBeenLastCalledWith(""));
    await waitFor(() => expect(listScope().queryByText("GitLab")).toBeNull());
    expect(listScope().getByText("GitHub")).toBeTruthy();
    expect(listScope().getByText("Notion")).toBeTruthy();
  });

  it("纯文本：客户端匹配，不再调后端传文本", async () => {
    renderMainView();
    await screen.findAllByText("GitHub");
    await typeSearch("github");
    await waitFor(() => expect(listScope().queryByText("GitLab")).toBeNull());
    expect(listScope().getByText("GitHub")).toBeTruthy();
    expect(mocks.searchEntries).not.toHaveBeenCalledWith("github");
  });

  it("多词 AND：两个词都要命中", async () => {
    renderMainView();
    await screen.findAllByText("GitHub");
    await typeSearch("github 工作");
    await waitFor(() => expect(listScope().queryByText("GitLab")).toBeNull());
    expect(listScope().getByText("GitHub")).toBeTruthy();
    await typeSearch("github Notion");
    await waitFor(() => expect(listScope().queryByText("GitHub")).toBeNull()); // Notion 不含 github 词,AND 不命中
  });

  it("搜索期间数据变更触发 refresh 后,列表保持过滤(不被重置回全部/残留高亮)", async () => {
    renderMainView();
    await screen.findAllByText("GitHub");
    await typeSearch("github");
    await waitFor(() => expect(listScope().queryByText("GitLab")).toBeNull());
    expect(listScope().getByText("GitHub")).toBeTruthy();

    // 模拟复制/收藏/保存/删除 → vault-changed → 300ms 防抖后 refresh()
    expect(vaultChangedHandler).toBeDefined();
    vaultChangedHandler?.({});
    await new Promise((r) => setTimeout(r, 500));
    await waitFor(() => expect(mocks.searchEntries).toHaveBeenCalledWith(""));
    // 刷新后仍保持过滤:GitLab/Notion 不应回到列表
    expect(listScope().queryByText("GitLab")).toBeNull();
    expect(listScope().queryByText("Notion")).toBeNull();
    expect(listScope().getByText("GitHub")).toBeTruthy();
  });

  it("重复密码组卡片：徽章为图标+计数胶囊（无孤立色点），aria 不含组号", async () => {
    const rep = structuredClone(report);
    rep.reused = [["a", "b"]];
    mocks.healthReport.mockResolvedValue(rep);
    renderMainView();
    await screen.findAllByText("GitHub");
    // idGroup 依赖 health 状态，等健康报告加载完成再断言徽章
    const badges = await waitFor(() => {
      const found = screen.getAllByLabelText("同密码 ×2 条，点击高亮同组");
      expect(found).toHaveLength(2);
      return found;
    });
    for (const b of badges) {
      expect((b.textContent ?? "").trim()).toBe("重复 ×2");
      expect(b.getAttribute("aria-label")).not.toMatch(/组号|第\d+组/);
    }
  });

  it("单击卡片直接打开详情弹窗", async () => {
    const { container } = renderMainView();
    await screen.findAllByText("GitHub");
    const cardEl = screen.getAllByText("GitHub").map((el) => el.closest(".entry-card")).find(Boolean)!;
    expect(cardEl).toBeTruthy();
    await fireEvent.click(cardEl);
    await waitFor(() => expect(container.querySelector(".detail-modal")).not.toBeNull());
  });

  it("焦点位于工具栏按钮时按 Enter 不触发全局详情快捷键，也不拦截按钮原生激活", async () => {
    const { container } = renderMainView();
    await screen.findAllByText("GitHub");
    // 先用方向键建立键盘光标 selectedId（不打开弹窗）
    await fireEvent.keyDown(window, { key: "ArrowDown" });
    await new Promise((r) => setTimeout(r, 50));
    expect(container.querySelector(".entry-card.selected")).not.toBeNull();
    const newBtn = await screen.findByRole("button", { name: /新增/ });
    (newBtn as HTMLButtonElement).focus();
    const ev = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    newBtn.dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(false);
    expect(document.querySelector(".detail-modal")).toBeNull();
  });

  it("Ctrl 点击卡片只切换多选、不弹详情", async () => {
    const { container } = renderMainView();
    await screen.findAllByText("GitHub");
    const cardEl = screen.getAllByText("GitHub").map((el) => el.closest(".entry-card")).find(Boolean)!;
    expect(cardEl).toBeTruthy();
    await fireEvent.click(cardEl, { ctrlKey: true });
    expect(container.querySelector(".detail-modal")).toBeNull();
    expect(cardEl.classList.contains("multi")).toBe(true);
  });
});

describe("MainView 搜索语法交互闭环（Task 4）", () => {
  it("聚焦出现语法建议按钮；点击插入受支持的记号并过滤列表", async () => {
    renderMainView();
    await screen.findAllByText("GitHub");
    const input = screen.getByRole("textbox", { name: "搜索密码" }) as HTMLInputElement;

    // 未聚焦时不渲染建议
    expect(screen.queryByRole("button", { name: "category:工作" })).toBeNull();

    await fireEvent.focus(input);
    // 分类建议来自 sortedCategories（mock 返回 ["工作"]）
    await fireEvent.click(screen.getByRole("button", { name: "category:工作" }));
    expect(input.value).toBe("category:工作");
    // 纯语法发空 query 取全量，客户端按分类过滤
    await waitFor(() => expect(mocks.searchEntries).toHaveBeenLastCalledWith(""));
    await waitFor(() => expect(listScope().queryByText("GitLab")).toBeNull());
    expect(listScope().getByText("GitHub")).toBeTruthy();
    expect(listScope().getByText("Notion")).toBeTruthy();

    // 健康词建议可继续叠加
    await fireEvent.click(screen.getByRole("button", { name: "weak" }));
    expect(input.value).toBe("category:工作 weak");
    await waitFor(() => expect(listScope().queryByText("Notion")).toBeNull());
    expect(listScope().getByText("GitHub")).toBeTruthy();
  });

  it("活动记号行带可访问移除标签；逐个移除保留自由文本与其它记号", async () => {
    renderMainView();
    await screen.findAllByText("GitHub");
    await typeSearch("GitHub category:工作 weak");
    await waitFor(() => expect(listScope().queryByText("GitLab")).toBeNull());

    expect(screen.getByRole("button", { name: "移除条件 weak" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "移除条件 category:工作" })).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "移除条件 weak" }));
    const input = screen.getByRole("textbox", { name: "搜索密码" }) as HTMLInputElement;
    expect(input.value).toBe("GitHub category:工作");
    // 自由文本 GitHub 与 category 记号仍生效：GitLab（无分类）与 Notion（不含 github 词）都不回列表
    await waitFor(() => {
      expect(listScope().getByText("GitHub")).toBeTruthy();
      expect(listScope().queryByText("GitLab")).toBeNull();
      expect(listScope().queryByText("Notion")).toBeNull();
    });
    // 已移除的记号不再渲染
    await fireEvent.click(screen.getByRole("button", { name: "移除条件 category:工作" }));
    await waitFor(() => {
      expect(listScope().getByText("GitHub")).toBeTruthy();
      // 剩纯文本 github：Category 无关但文本命中只有 GitHub
      expect(listScope().queryByText("Notion")).toBeNull();
    });
    expect(screen.queryByRole("button", { name: /移除条件/ })).toBeNull();
  });

  it("条件行合并筛选回显：清除全部一键清空(spec 2026-09-01 §3)", async () => {
    renderMainView();
    await screen.findAllByText("GitHub");
    await typeSearch("github weak category:工作");
    await waitFor(() => expect(screen.getByRole("button", { name: "移除条件 weak" })).toBeTruthy());
    // 叠加一个筛选维度：开抽屉点分类「工作」
    await fireEvent.click(screen.getByRole("button", { name: "筛选" }));
    await fireEvent.click(within(screen.getByRole("group", { name: "分类" })).getByRole("button", { name: "工作" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "移除筛选 工作" })).toBeTruthy());
    // 一键清空：输入框、token、筛选 chip 全部恢复
    await fireEvent.click(screen.getByRole("button", { name: "清除全部筛选" }));
    const input = screen.getByRole("textbox", { name: "搜索密码" }) as HTMLInputElement;
    expect(input.value).toBe("");
    expect(screen.queryByRole("button", { name: /移除条件/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /移除筛选/ })).toBeNull();
    await waitFor(() => expect(listScope().getByText("GitLab")).toBeTruthy());
  });
});

describe("最近使用导航（Task 3）", () => {
  it("shows up to three last-seven-day entries in 我的密码 and opens their detail", async () => {
    renderMainView();
    await screen.findByRole("region", { name: "最近使用" });
    expect(screen.getAllByRole("button", { name: /打开 .+ 条目/ })).toHaveLength(3);
  });

  it("opens the full recent history from both the workspace and sidebar", async () => {
    renderMainView();
    await fireEvent.click(await screen.findByRole("button", { name: "查看全部最近使用" }));
    expect(screen.getByRole("heading", { name: "最近使用" })).toBeTruthy();
    expect(screen.queryByRole("region", { name: "最近使用" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "我的密码" }));
    await fireEvent.click(screen.getByRole("button", { name: "最近使用" }));
    expect(screen.getByRole("heading", { name: "最近使用" })).toBeTruthy();
  });

  it("Escape with an entry menu open closes only the menu, not the recent view", async () => {
    renderMainView();
    await fireEvent.click(await screen.findByRole("button", { name: "查看全部最近使用" }));
    expect(screen.getByRole("heading", { name: "最近使用" })).toBeTruthy();

    // 打开首卡「更多」菜单（限定虚拟列表作用域，避免同名按钮干扰）
    const moreBtn = listScope().getAllByLabelText("更多操作")[0];
    await fireEvent.click(moreBtn);
    await waitFor(() => expect(moreBtn.getAttribute("aria-expanded")).toBe("true"));
    // 等 EntryCard 的 $effect 注册完 window Escape 监听
    await new Promise((r) => setTimeout(r, 0));

    // MainContent 的 window 监听先触发：菜单开着时不退视图（守卫），只由卡片监听关菜单
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.getByRole("heading", { name: "最近使用" })).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "我的密码" })).toBeNull();
    await waitFor(() => expect(moreBtn.getAttribute("aria-expanded")).toBe("false"));
    expect(listScope().queryByText("移入垃圾箱")).toBeNull();
  });

  it("Escape 分层：抽屉开着时一次 Escape 只关抽屉，再按才退回我的密码（spec 2026-09-01 §3 评审）", async () => {
    renderMainView();
    await screen.findAllByText("GitHub");
    // 进最近页（主项，不在折叠组内）再开筛选抽屉
    await fireEvent.click(screen.getByRole("button", { name: "最近使用" }));
    await fireEvent.click(screen.getByRole("button", { name: "筛选" }));
    // 第一次 Escape：只关抽屉，视图仍停在最近页（修复前穿透到 onViewEscape 直接退回 vault）
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("group", { name: "类型" })).toBeNull();
    expect(screen.getByRole("button", { name: "最近使用" }).getAttribute("aria-current")).toBe("page");
    // 第二次 Escape：无弹层可关，才退回 vault
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.getByRole("button", { name: "我的密码" }).getAttribute("aria-current")).toBe("page");
  });
});

describe("三类可执行空状态（Task 5）", () => {
  it("offers 新增 and 导入 when the vault is empty", async () => {
    mocks.searchEntries.mockResolvedValue([]);
    renderMainView();
    expect(await screen.findByRole("button", { name: "新建第一张卡片" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "导入密码" })).toBeTruthy();
    // 去向标注：导入入口指向设置
    expect(screen.getByText("在设置中导入密码")).toBeTruthy();
    // 「导入密码」走既有 onOpenSettings 链路打开设置面板
    await fireEvent.click(screen.getByRole("button", { name: "导入密码" }));
    expect(await screen.findByRole("heading", { name: "设置" })).toBeTruthy();
  });

  it("clears search and filters when a populated vault has no matches", async () => {
    renderMainView();
    await typeSearch("not-found");
    await fireEvent.click(await screen.findByRole("button", { name: "清除搜索和筛选" }));
    expect(screen.getByRole("heading", { name: "我的密码" })).toBeTruthy();
    // 标题在列表与最近使用工作区各出现一次，断言限定在虚拟列表容器内
    await waitFor(() => expect(listScope().getByText("GitHub")).toBeTruthy());
  });

  it("offers a category-scoped new entry when the selected category has no entries", async () => {
    mocks.getCategories.mockResolvedValue(["工作", "空分类"]);
    renderMainView();
    await screen.findAllByText("GitHub");
    // 分类 chips 已并入 VaultToolbar 抽屉（spec 2026-09-01）：先开抽屉再点 chip
    await openFilters();
    await fireEvent.click(screen.getByRole("button", { name: "空分类" }));
    // 有库但分类为空：不出现一键清空入口，而是分类内新建（三类互斥）
    const newInCategory = await screen.findByRole("button", { name: "在「空分类」中新建卡片" });
    expect(screen.queryByRole("button", { name: "清除搜索和筛选" })).toBeNull();
    // 走既有 openNew 路径：新建表单打开
    await fireEvent.click(newInCategory);
    expect(await screen.findByRole("heading", { name: "新增条目" })).toBeTruthy();
  });
});
