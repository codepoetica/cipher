// src/lib/components/Sidebar.test.ts
// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import Sidebar from "$lib/components/Sidebar.svelte";

const onNav = vi.fn<(id: string) => void>();
const onClose = vi.fn<() => void>();

beforeEach(() => {
  onNav.mockClear();
  onClose.mockClear();
  localStorage.clear();
});

describe("Sidebar(收敛式)", () => {
  it("渲染 5 个常驻项 + 底部图标行 + 锁定;安全工具组默认折叠", () => {
    render(Sidebar, { onNav, onClose });
    for (const name of ["我的密码", "最近使用", "健康报告", "时间机器", "垃圾箱"]) {
      expect(screen.getByRole("button", { name: new RegExp(name) })).toBeTruthy();
    }
    // 折叠组头可见,子项不可见
    expect(screen.getByRole("button", { name: /安全工具/ })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /重复密码/ })).toBeNull();
    // 底部图标行(title 定位)+ 锁定
    expect(screen.getByTitle("分类管理")).toBeTruthy();
    expect(screen.getByTitle("切换主题")).toBeTruthy();
    expect(screen.getByTitle("设置")).toBeTruthy();
    expect(screen.getByTitle("帮助")).toBeTruthy();
    expect(screen.getByRole("button", { name: /锁定/ })).toBeTruthy();
  });

  it("展开安全工具显示三个子项并持久化;再次渲染保持展开", async () => {
    const { unmount } = render(Sidebar, { onNav, onClose });
    await fireEvent.click(screen.getByRole("button", { name: /安全工具/ }));
    expect(screen.getByRole("button", { name: /重复密码/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /重复卡片/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: /统计/ })).toBeTruthy();
    expect(localStorage.getItem("cipher.sidebar.toolsExpanded")).toBe("1");
    unmount();
    render(Sidebar, { onNav, onClose });
    expect(screen.getByRole("button", { name: /重复密码/ })).toBeTruthy();
  });

  it("localStorage 不可用时折叠状态读写不抛错", () => {
    const orig = Storage.prototype.getItem;
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("blocked");
    });
    expect(() => render(Sidebar, { onNav, onClose })).not.toThrow();
    vi.spyOn(Storage.prototype, "getItem").mockRestore();
    expect(orig).toBeTruthy();
  });

  it("点击统一走 onNav + onClose", async () => {
    render(Sidebar, { onNav, onClose });
    await fireEvent.click(screen.getByRole("button", { name: "我的密码" }));
    await fireEvent.click(screen.getByTitle("设置"));
    await fireEvent.click(screen.getByRole("button", { name: /锁定/ }));
    expect(onNav).toHaveBeenNthCalledWith(1, "vault");
    expect(onNav).toHaveBeenNthCalledWith(2, "settings");
    expect(onNav).toHaveBeenNthCalledWith(3, "lock");
    expect(onClose).toHaveBeenCalledTimes(3);
  });

  it("activeId 高亮:aria-current=page 仅落在匹配项", () => {
    render(Sidebar, { onNav, onClose, activeId: "reused" });
    // 先展开组才能查到子项
    fireEvent.click(screen.getByRole("button", { name: /安全工具/ }));
    expect(screen.getByRole("button", { name: /重复密码/ }).getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("button", { name: "我的密码" }).getAttribute("aria-current")).toBeNull();
    // 底部图标行不参与高亮
    expect(screen.getByTitle("分类管理").getAttribute("aria-current")).toBeNull();
  });

  it("抽屉关闭按钮:点击触发 onClose", async () => {
    render(Sidebar, { onNav, onClose, open: true });
    await fireEvent.click(screen.getByRole("button", { name: /关闭导航/ }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("计数徽标:>0 渲染,0 隐藏;checking 显示省略号", () => {
    const { unmount: unmountFirst } = render(Sidebar, {
      onNav, onClose,
      counts: { health: 18, reused: 3, dupCards: 2, trash: 5 },
    });
    expect(screen.getByRole("button", { name: /健康报告/ }).textContent).toContain("18");
    expect(screen.getByRole("button", { name: /垃圾箱/ }).textContent).toContain("5");
    unmountFirst();
    const { unmount } = render(Sidebar, {
      onNav, onClose, checking: true,
      counts: { health: 0, reused: 0, dupCards: 0, trash: 0 },
    });
    expect(screen.getByRole("button", { name: /健康报告/ }).textContent).toContain("…");
    expect(screen.getByRole("button", { name: /垃圾箱/ }).textContent).not.toContain("0");
    unmount();
  });

  it("品牌锚点与三个分组标签渲染，nav id 集合不变", async () => {
    const seen: string[] = [];
    const { container } = render(Sidebar, { onNav: (id: string) => seen.push(id), onClose });
    expect(screen.getByText("密语")).toBeTruthy();
    for (const label of ["保险库", "健康", "更多"]) {
      expect(screen.getByText(label)).toBeTruthy();
    }
    expect(document.querySelector(".sidebar-brand svg")).toBeTruthy();

    // M8：nav id 全集断言——展开安全工具组后点击全部导航，收集 id 比对
    const expected = ["vault", "recent", "timemachine", "health", "trash", "reused", "dupCards", "stats", "categories", "theme", "settings", "help", "lock"];
    await fireEvent.click(screen.getByRole("button", { name: /安全工具/ })); // 展开折叠组
    for (const name of ["我的密码", "最近使用", "时间机器", "健康报告", "垃圾箱", "重复密码", "重复卡片", "统计", "锁定"]) {
      await fireEvent.click(screen.getByRole("button", { name: new RegExp(name) }));
    }
    for (const title of ["分类管理", "切换主题", "设置", "帮助"]) {
      await fireEvent.click(screen.getByTitle(title));
    }
    expect(seen.sort()).toEqual([...expected].sort());
    expect(container).toBeTruthy();
  });
});
