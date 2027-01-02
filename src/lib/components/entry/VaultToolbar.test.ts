// src/lib/components/entry/VaultToolbar.test.ts
// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { HealthReport } from "$lib/types";
import VaultToolbar from "$lib/components/entry/VaultToolbar.svelte";

const health: HealthReport = {
  weak: [{ id: "a", reason: "too_short" }], reused: [["a", "b"]], expired: ["c"],
  similar: [], stale: ["d"], pwned: [], score: 90, no2fa: [], phishing: [],
  insecure_http: ["e"],
};
const onSearchInput = vi.fn<(v: string) => void>();
const onSearchEnter = vi.fn<() => void>();
const onClearAll = vi.fn<() => void>();

function baseProps() {
  return {
    query: "", sortBy: "default" as const, healthFilter: null, typeFilter: null,
    category: "全部", favoriteOnly: false, keyOnly: false,
    health, typeCounts: { login: 9, card: 1 }, keyCount: 2,
    sortedCategories: ["工作", "银行"], hasEntries: true, viewModalsOpen: false,
    onSearchInput, onSearchEnter, onClearAll,
  };
}
function input() {
  return screen.getByRole("textbox", { name: "搜索密码" }) as HTMLInputElement;
}

beforeEach(() => {
  [onSearchInput, onSearchEnter, onClearAll].forEach((m) => m.mockClear());
});

describe("VaultToolbar", () => {
  it("搜索框:aria-label/placeholder/输入回调/Enter 回调", async () => {
    render(VaultToolbar, { ...baseProps() });
    await fireEvent.input(input(), { target: { value: "github" } });
    expect(onSearchInput).toHaveBeenLastCalledWith("github");
    await fireEvent.keyDown(input(), { key: "Enter" });
    expect(onSearchEnter).toHaveBeenCalled();
  });

  it("筛选按钮:hasEntries=false 不渲染;角标=激活筛选数;0 时角标隐藏", async () => {
    const { unmount } = render(VaultToolbar, { ...baseProps(), hasEntries: false });
    expect(screen.queryByRole("button", { name: /筛选/ })).toBeNull();
    unmount();
    const { unmount: u2 } = render(VaultToolbar, { ...baseProps() });
    const btn = screen.getByRole("button", { name: /筛选/ });
    expect(btn.textContent).not.toMatch(/\d/); // 无激活 → 无角标
    u2();
    render(VaultToolbar, { ...baseProps(), healthFilter: "weak", category: "银行", keyOnly: true });
    // 精确名定位:此时条件行已回显「清除全部筛选」按钮,/筛选/ 子串会同时命中两者
    expect(screen.getByRole("button", { name: "筛选" }).textContent).toContain("3");
  });

  it("抽屉打开:三组 chips 齐全(健康含条件显隐 HTTP、类型含密钥、分类含仅星标)", async () => {
    render(VaultToolbar, { ...baseProps() });
    expect(screen.queryByRole("group", { name: "健康" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: /筛选/ }));
    const g = (n: string) => within(screen.getByRole("group", { name: n }));
    expect(g("健康").getByRole("button", { name: /弱密码/ }).textContent).toContain("1");
    expect(g("健康").getByRole("button", { name: /HTTP/ }).textContent).toContain("1");
    expect(g("健康").queryByRole("button", { name: /HIBP/ })).toBeNull(); // pwned=0 隐藏
    expect(g("类型").getByRole("button", { name: /^登录/ })).toBeTruthy();
    expect(g("类型").getByRole("button", { name: /密钥/ }).textContent).toContain("2");
    expect(g("分类").getByRole("button", { name: "工作" })).toBeTruthy();
    expect(g("分类").getByRole("button", { name: /仅星标/ })).toBeTruthy();
  });

  it("到期筛选 chip 改述为「久未变更」(expired token 与筛选键不变)", async () => {
    render(VaultToolbar, { ...baseProps() });
    await fireEvent.click(screen.getByRole("button", { name: /筛选/ }));
    expect(
      within(screen.getByRole("group", { name: "健康" })).getByRole("button", { name: /久未变更/ })
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^到期/ })).toBeNull();
  });

  it("点 chip 写回 bindable 并回显到条件行;× 单删", async () => {
    render(VaultToolbar, { ...baseProps() });
    await fireEvent.click(screen.getByRole("button", { name: /筛选/ }));
    const chip = within(screen.getByRole("group", { name: "健康" })).getByRole("button", { name: /弱密码/ });
    await fireEvent.click(chip);
    // bindable 写回:props 实例状态经 class:active 反映
    expect(chip.className).toContain("active");
    // 条件行回显 + × 移除
    const cond = screen.getByRole("button", { name: "移除筛选 弱密码" });
    await fireEvent.click(cond);
    expect(screen.queryByRole("button", { name: "移除筛选 弱密码" })).toBeNull();
  });

  it("条件行:搜索 token 与筛选 chip 并排;清除全部一键清空", async () => {
    render(VaultToolbar, { ...baseProps(), query: "github weak category:工作", healthFilter: "weak" });
    expect(screen.getByRole("button", { name: "移除条件 weak" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "移除条件 category:工作" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "移除筛选 弱密码" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "清除全部筛选" }));
    expect(onClearAll).toHaveBeenCalledTimes(1);
  });

  it("token 单删:重写 query 并回调 onSearchInput", async () => {
    render(VaultToolbar, { ...baseProps(), query: "github weak" });
    await fireEvent.click(screen.getByRole("button", { name: "移除条件 weak" }));
    expect(onSearchInput).toHaveBeenLastCalledWith("github");
  });

  it("? 圆钮:速查按钮内含圆形「?」芯片与 title 提示(spec §3 可辨识 affordance)", () => {
    render(VaultToolbar, { ...baseProps() });
    const btn = screen.getByRole("button", { name: "搜索语法速查" });
    expect(btn.getAttribute("title")).toBe("搜索语法速查");
    expect(btn.querySelector(".syntax-dot")?.textContent).toBe("?");
  });

  it("? 速查 popover:分段示例可点选插入", async () => {
    render(VaultToolbar, { ...baseProps() });
    await fireEvent.click(screen.getByRole("button", { name: "搜索语法速查" }));
    expect(screen.getByText(/字段过滤/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "category:银行" }));
    expect(onSearchInput).toHaveBeenLastCalledWith("category:银行");
  });

  it("聚焦提示一行化 + 更多语法打开 popover", async () => {
    render(VaultToolbar, { ...baseProps(), sortedCategories: ["工作"] });
    expect(screen.queryByRole("button", { name: "category:工作" })).toBeNull();
    await fireEvent.focus(input());
    expect(screen.getByRole("button", { name: "category:工作" })).toBeTruthy(); // 既有测试锚点保留
    await fireEvent.click(screen.getByRole("button", { name: "更多语法" }));
    expect(screen.getByText(/字段过滤/)).toBeTruthy();
  });

  it("Escape 关闭层级:popover → drawer;viewModalsOpen 时让位", async () => {
    const cmp = render(VaultToolbar, { ...baseProps() });
    await fireEvent.click(screen.getByRole("button", { name: "搜索语法速查" }));
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByText(/字段过滤/)).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: /筛选/ }));
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("group", { name: "健康" })).toBeNull();
    // viewModalsOpen=true:不拦截 Escape(由 MainView 关弹层)
    cmp.unmount();
    render(VaultToolbar, { ...baseProps(), viewModalsOpen: true });
    await fireEvent.click(screen.getByRole("button", { name: /筛选/ }));
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.getByRole("group", { name: "健康" })).toBeTruthy();
  });

  it("点外关闭:pointerdown 在搜索区外收起抽屉,区内(按钮/chips)不关,关闭态无副作用", async () => {
    render(VaultToolbar, { ...baseProps() });
    // 关闭态:区外 pointerdown 不产生副作用
    await fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("group", { name: "健康" })).toBeNull();
    // 展开后:区内 pointerdown(筛选按钮、chip)不关
    await fireEvent.click(screen.getByRole("button", { name: "筛选" }));
    expect(screen.getByRole("group", { name: "健康" })).toBeTruthy();
    await fireEvent.pointerDown(screen.getByRole("button", { name: "筛选" }));
    const chip = within(screen.getByRole("group", { name: "健康" })).getByRole("button", { name: /弱密码/ });
    await fireEvent.pointerDown(chip);
    expect(screen.getByRole("group", { name: "健康" })).toBeTruthy();
    // 区外(document.body)pointerdown → 收起
    await fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("group", { name: "健康" })).toBeNull();
  });
});
