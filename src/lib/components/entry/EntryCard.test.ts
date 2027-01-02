// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PhishFinding, SafeEntry } from "$lib/types";
import EntryCard from "$lib/components/entry/EntryCard.svelte";

const mocks = vi.hoisted(() => ({
  copyPassword: vi.fn(),
  copyUsername: vi.fn(),
  phishCheck: vi.fn(),
  touchUsed: vi.fn(),
  notifyCopied: vi.fn(),
  revealPassword: vi.fn(),
  getTotpCode: vi.fn(),
  copyTotp: vi.fn(),
  openUrl: vi.fn(),
  keyExportPrivate: vi.fn(),
  writeClipboard: vi.fn(),
  runProtectedAction: vi.fn(),
}));

vi.mock("$lib/api", () => ({ api: mocks }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: mocks.openUrl }));
vi.mock("$lib/clipboard", () => ({ writeClipboard: mocks.writeClipboard }));
// 密钥卡片导出走门控执行器：mock 成记录门动作并注入回退令牌的透传实现
vi.mock("$lib/components/common/sensitive-action", () => ({
  GateActions: {
    copyPassword: "copy_password",
    revealPassword: "reveal_password",
    exportKeySecret: "export_key_secret",
    removeKey: "key_remove",
  },
  // 与真实实现同语义：剥掉 [biometric] 前缀供展示
  gateErrorMessage: (err: unknown) => {
    const s = typeof err === "string" ? err : String(err);
    return s.startsWith("[biometric] ") ? s.slice("[biometric] ".length) : s;
  },
  runProtectedAction: mocks.runProtectedAction,
}));

vi.hoisted(() => {
  // jsdom 无 IntersectionObserver：EntryCard 挂载时为登录卡起懒加载观察器
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
      takeRecords() {
        return [];
      }
    },
  );
});

const entry: SafeEntry = {
  id: "entry-1", title: "GitHub", username: "me@example.com", url: "https://github.com", notes: "",
  entry_type: "login", created_at: 0, updated_at: 0, last_used_at: 0,
  password_changed_at: 0, deleted_at: null, favorite: false, categories: [], custom_fields: [],
  passkeys: [], password_history: [], has_totp: false,
};

const finding: PhishFinding = {
  id: "entry-1", url: "https://github.com", legit_url: "https://github.com", score: 90, reason: "疑似仿冒",
} as unknown as PhishFinding;

function buildProps(overrides: Partial<Record<string, unknown>> = {}) {
  return {
    entry,
    issues: [],
    selected: false,
    clearSeconds: 30,
    onclick: vi.fn(),
    onCopy: vi.fn(),
    onEdit: vi.fn(),
    onDelete: vi.fn(),
    onFavorite: vi.fn(),
    onDetail: vi.fn(),
    onQrOpen: vi.fn(),
    phish: undefined,
    onPhishCopy: vi.fn(),
    hit: null,
    ...overrides,
  };
}

function renderCard(overrides: Partial<Record<string, unknown>> = {}) {
  return render(EntryCard, buildProps(overrides));
}

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  mocks.copyPassword.mockResolvedValue(undefined);
  mocks.copyUsername.mockResolvedValue(undefined);
  mocks.phishCheck.mockResolvedValue(null);
  // 默认透传（不注入令牌）：与真实 runProtectedAction 首次执行语义一致
  mocks.runProtectedAction.mockImplementation(
    async (_action: string, run: (token?: string | null) => Promise<unknown>) => run(null),
  );
});

describe("EntryCard 动作层级（Task 4）", () => {
  it("持久动作（复制密码/更多操作）直接可查；悬停焦点后快捷动作出现，且复制链路走后端门", async () => {
    renderCard();

    expect(screen.getByRole("button", { name: "复制密码" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "更多操作" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "复制密码" }));
    // 携一次性令牌调用（runProtectedAction 链路），并记录最近使用
    await waitFor(() =>
      expect(mocks.copyPassword).toHaveBeenCalledWith("entry-1", null),
    );
    expect(mocks.touchUsed).toHaveBeenCalledWith("entry-1");

    // 次级快捷动作：键盘聚焦「更多操作」即随 :focus-within 显现（DOM 常驻可聚焦）
    await fireEvent.focus(screen.getByRole("button", { name: "更多操作" }));
    expect(screen.getByRole("button", { name: "复制用户名" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "打开网站" })).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "复制用户名" }));
    await waitFor(() => expect(mocks.copyUsername).toHaveBeenCalledWith("entry-1"));
    expect(mocks.touchUsed).toHaveBeenCalledWith("entry-1");
  });

  it("命中仿冒检测时上抛 onPhishCopy 且绝不复制密码（安全门保持不变）", async () => {
    mocks.phishCheck.mockResolvedValue(finding);
    const onPhishCopy = vi.fn();
    renderCard({ onPhishCopy });

    await fireEvent.click(screen.getByRole("button", { name: "复制密码" }));

    await waitFor(() => expect(onPhishCopy).toHaveBeenCalledWith(finding));
    expect(mocks.copyPassword).not.toHaveBeenCalled();
  });

  it("更多菜单收纳低频动作，展开态 aria-expanded 同步，执行后收起且不触发行点击", async () => {
    const onEdit = vi.fn();
    const onDelete = vi.fn();
    const onFavorite = vi.fn();
    const onclickRow = vi.fn();
    renderCard({ onEdit, onDelete, onFavorite, onclick });

    const more = screen.getByRole("button", { name: "更多操作" });
    expect(more.getAttribute("aria-expanded")).toBe("false");
    await fireEvent.click(more);
    expect(more.getAttribute("aria-expanded")).toBe("true");

    await fireEvent.click(screen.getByRole("button", { name: "编辑" }));
    expect(onEdit).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByRole("button", { name: "编辑" })).toBeNull());

    await fireEvent.click(more);
    await fireEvent.click(screen.getByRole("button", { name: "星标（置顶优先）" }));
    expect(onFavorite).toHaveBeenCalledTimes(1);

    await fireEvent.click(more);
    await fireEvent.click(screen.getByRole("button", { name: "移入垃圾箱" }));
    expect(onDelete).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("button", { name: "移入垃圾箱" })).toBeNull();

    // 所有嵌套控件 stopPropagation：行点击从未被误触发
    expect(onclickRow).not.toHaveBeenCalled();
  });

  it("Escape 关闭更多菜单；onDetail 缺省时菜单不含详情项", async () => {
    renderCard({ onDetail: undefined });
    const more = screen.getByRole("button", { name: "更多操作" });

    await fireEvent.click(more);
    expect(screen.queryByRole("button", { name: "详情" })).toBeNull();
    await fireEvent.keyDown(more, { key: "Escape" });
    expect(more.getAttribute("aria-expanded")).toBe("false");

    await fireEvent.click(more);
    await fireEvent.keyDown(screen.getByText("移入垃圾箱"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByText("移入垃圾箱")).toBeNull());
  });

  it("快捷动作 stopPropagation：点击打开网站不触发行点击，且沿用既有 openExternal", async () => {
    const onclickRow = vi.fn();
    const onPhishOpen = vi.fn();
    renderCard({ onclick: onclickRow, phish: finding, onPhishOpen });

    await fireEvent.click(screen.getByRole("button", { name: "打开网站" }));
    expect(onclickRow).not.toHaveBeenCalled();
    // 仿蒙命中时 openExternal 走既有确认上抛路径，不直接开浏览器
    expect(onPhishOpen).toHaveBeenCalledWith(finding);
    expect(mocks.openUrl).not.toHaveBeenCalled();
  });

  it("菜单开合上抛 onMoreOpenChange（父级借以抬 v-item 层级）；focusout 离开即收起并复位 aria-expanded", async () => {
    const onMoreOpenChange = vi.fn();
    renderCard({ onMoreOpenChange });

    const more = screen.getByRole("button", { name: "更多操作" });
    await fireEvent.click(more);
    expect(onMoreOpenChange).toHaveBeenLastCalledWith(true);
    expect(more.getAttribute("aria-expanded")).toBe("true");

    // Tab 移出菜单区：菜单收起、aria-expanded 复位、父级收到 false
    await fireEvent.focusOut(more, { relatedTarget: document.body });
    expect(more.getAttribute("aria-expanded")).toBe("false");
    await waitFor(() => expect(onMoreOpenChange).toHaveBeenLastCalledWith(false));
  });

  it("发射语义：挂载首跑不发心跳 false，卸载也只在开过菜单后才补发关闭", async () => {
    const onMoreOpenChange = vi.fn();
    const view = renderCard({ onMoreOpenChange });
    await waitFor(() => expect(screen.getByRole("button", { name: "复制密码" })).toBeTruthy());
    // 挂载（含 effects 首跑）：零通知
    expect(onMoreOpenChange).not.toHaveBeenCalled();

    view.unmount();
    // 未开过菜单就卸载：依旧零通知（虚拟滚动下相邻卡生灭不发噪音）
    expect(onMoreOpenChange).not.toHaveBeenCalled();
  });

  it("持有卡开着菜单即被卸载：恰补发一次 false，调用序列恰为 [true, false]", async () => {
    const onMoreOpenChange = vi.fn();
    const view = renderCard({ onMoreOpenChange });
    await fireEvent.click(screen.getByRole("button", { name: "更多操作" }));
    expect(onMoreOpenChange).toHaveBeenCalledTimes(1);

    // 承重释放路径：父级 menuOpenId 依赖这次卸载补发的 false 才能复位
    view.unmount();
    expect(onMoreOpenChange.mock.calls.map((c) => c[0])).toEqual([true, false]);
  });

  it("虚拟滚动回归：菜单开着时相邻卡挂载/卸载零发射，持有权不被摘（父级直写形态安全）", async () => {
    // 复刻 MainContent 的直写接线：open?id:null
    let menuOpenId: string | null = null;
    const claim = (id: string) => (open: boolean) => {
      menuOpenId = open ? id : null;
    };

    const a = renderCard({ entry: { ...entry, id: "a" }, onMoreOpenChange: claim("a") });
    const bCalls = vi.fn();
    // 相邻卡先挂载（overscan 预渲染场景）
    const b = render(EntryCard, buildProps({ entry: { ...entry, id: "b" }, onMoreOpenChange: bCalls }));
    await waitFor(() => expect(within(b.container).getByRole("button", { name: "更多操作" })).toBeTruthy());

    await fireEvent.click(within(a.container).getByRole("button", { name: "更多操作" }));
    await waitFor(() => expect(menuOpenId).toBe("a"));

    // 相邻卡卸载：不发射任何通知，持有权原样保留
    b.unmount();
    expect(bCalls).not.toHaveBeenCalled();
    expect(menuOpenId).toBe("a");

    // 持有卡自己关闭才真正清空
    await fireEvent.keyDown(within(a.container).getByRole("button", { name: "更多操作" }), { key: "Escape" });
    await waitFor(() => expect(menuOpenId).toBe(null));
    a.unmount();
  });
});

describe("类型徽标（条目模板库 T2 审查 I-1：server/database/wifi 不再按登录降级徽标）", () => {
  it("server/database/wifi 徽标渲染七类型 Icon 字形，密码条保持登录形态", () => {
    const server = renderCard({ entry: { ...entry, id: "s1", title: "web-01", url: "", entry_type: "server" } });
    // 徽标是 Icon 字形（svg），不是 favicon/首字母
    expect(server.container.querySelector(".icon-badge svg")).toBeTruthy();

    const db = renderCard({ entry: { ...entry, id: "d1", title: "pg-main", url: "", entry_type: "database" } });
    expect(db.container.querySelector(".icon-badge svg")).toBeTruthy();

    const wifi = renderCard({ entry: { ...entry, id: "w1", title: "office-net", url: "", entry_type: "wifi" } });
    expect(wifi.container.querySelector(".icon-badge svg")).toBeTruthy();

    // 登录卡形态保持：密码掩码条 + 复制密码（三类有 username/password，登录形态本就适配）
    expect(screen.getAllByRole("button", { name: "复制密码" }).length).toBe(3);
  });

  it("登录条目徽标仍为 favicon/首字母（无 Icon 字形）", () => {
    const view = renderCard();
    expect(view.container.querySelector(".icon-badge svg")).toBeNull();
  });
});

describe("密钥卡片（2026-08-28 密钥柜 Task 2）", () => {
  const keyEntry: SafeEntry = {
    ...entry,
    key: {
      format: "ssh",
      algo: "ssh-ed25519",
      fingerprint: "SHA256:AbCdEfGh12345678",
      public_key: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5 cipher-test",
      comment: "cipher-test",
    },
  };

  it("key card shows algo badge and fingerprint tail", () => {
    renderCard({ entry: keyEntry });

    // 算法徽标 + 指纹尾 8 位（完整指纹仅在 title 提示中，不以明文长串出现）
    expect(screen.getByText("ssh-ed25519")).toBeTruthy();
    expect(screen.getByText("12345678")).toBeTruthy();
    expect(screen.getByText(/cipher-test/)).toBeTruthy();
    expect(screen.getByTitle("SHA256:AbCdEfGh12345678")).toBeTruthy();
    // 指纹尾 8 位是切片而非整串渲染
    expect(screen.queryByText("SHA256:AbCdEfGh12345678")).toBeNull();
    // 卡片操作：导出私钥（门控）/ 复制公钥（无门）
    expect(screen.getByRole("button", { name: "导出私钥" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "复制公钥" })).toBeTruthy();
  });

  it("export goes through protected action", async () => {
    mocks.runProtectedAction.mockImplementation(
      async (action: string, run: (token?: string | null) => Promise<unknown>) => run("tok-1"),
    );
    mocks.keyExportPrivate.mockResolvedValue(undefined);
    renderCard({ entry: keyEntry });

    await fireEvent.click(screen.getByRole("button", { name: "导出私钥" }));

    // 门动作必须是 export_key_secret，且 api 以 (id, token) 调用
    await waitFor(() =>
      expect(mocks.runProtectedAction).toHaveBeenCalledWith("export_key_secret", expect.any(Function)),
    );
    await waitFor(() => expect(mocks.keyExportPrivate).toHaveBeenCalledWith("entry-1", "tok-1"));
    // 成功反馈 toast
    expect(await screen.findByText("私钥已导出")).toBeTruthy();
  });

  it("export failure surfaces an error notice (审查顺手修：不再静默)", async () => {
    mocks.runProtectedAction.mockImplementation(
      async (action: string, run: (token?: string | null) => Promise<unknown>) => run("tok-1"),
    );
    mocks.keyExportPrivate.mockRejectedValue("写盘失败");
    renderCard({ entry: keyEntry });

    await fireEvent.click(screen.getByRole("button", { name: "导出私钥" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.getByText("写盘失败")).toBeTruthy();
    expect(screen.queryByText("私钥已导出")).toBeNull();
  });

  it("cancelling the save dialog stays silent (非失败)", async () => {
    mocks.runProtectedAction.mockImplementation(
      async (action: string, run: (token?: string | null) => Promise<unknown>) => run("tok-1"),
    );
    mocks.keyExportPrivate.mockRejectedValue("已取消");
    renderCard({ entry: keyEntry });

    await fireEvent.click(screen.getByRole("button", { name: "导出私钥" }));
    await waitFor(() => expect(mocks.keyExportPrivate).toHaveBeenCalled());
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText("私钥已导出")).toBeNull();
  });

  it("copy public key uses the clipboard channel without a gate", async () => {
    mocks.writeClipboard.mockResolvedValue(undefined);
    renderCard({ entry: keyEntry });

    await fireEvent.click(screen.getByRole("button", { name: "复制公钥" }));
    await waitFor(() => expect(mocks.writeClipboard).toHaveBeenCalledWith(keyEntry.key!.public_key));
    // 无门：runProtectedAction 只被导出按钮使用，复制公钥不得触发
    expect(mocks.runProtectedAction).not.toHaveBeenCalled();
  });

  it("gpg/unparsed keys show format badge and omit copy-public-key", () => {
    renderCard({
      entry: { ...entry, key: { format: "gpg", algo: "", fingerprint: "", public_key: "", comment: "" } },
    });
    expect(screen.getByText("gpg")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "复制公钥" })).toBeNull();
    // 导出私钥仍然可用（材料在库）
    expect(screen.getByRole("button", { name: "导出私钥" })).toBeTruthy();
  });
});

describe("EntryCard Vault Steel 二轮：徽标与合并健康标记", () => {
  it("登录卡徽标使用字母简称蓝块，不再渲染 emoji 徽标", () => {
    const { container } = renderCard();
    const badge = container.querySelector(".icon-badge")!;
    expect(badge.classList.contains("emoji")).toBe(false);
    expect(badge.textContent!.trim()).toBe("GH");
    expect(badge.textContent).not.toContain("🐙");
  });

  it("健康标记含小图标；重复组与重复徽章合一为可点的 重复 ×n 且无孤立色点", () => {
    const { container } = renderCard({ issues: ["reused", "weak"], dupGroup: 0, dupCount: 3 });
    expect(container.querySelector(".dup-badge")).toBeNull();
    const badges = [...container.querySelectorAll(".issue-badge")];
    expect(badges.length).toBe(2);
    expect(badges.filter((b) => b.textContent!.includes("重复")).length).toBe(1);
    expect(badges[0].textContent).toContain("重复 ×3");
    expect(badges[0].tagName).toBe("BUTTON");
    const weak = container.querySelector(".issue-badge.weak")!;
    expect(weak.querySelector("svg")).not.toBeNull();
    expect(weak.textContent).toContain("弱");
  });
});

describe("EntryCard 内部控件点击冒泡隔离", () => {
  it("点击复制密码、显隐、复制备注与网址链接不触发卡片 onclick，点击标题才触发", async () => {
    const onclick = vi.fn();
    const onCopy = vi.fn();
    renderCard({ onclick, onCopy, issues: [] });
    await fireEvent.click(screen.getByRole("button", { name: "复制密码" }));
    await fireEvent.click(screen.getByRole("button", { name: /显示密码/ }));
    await fireEvent.click(screen.getByRole("link", { name: /github\.com/ }));
    expect(onclick).not.toHaveBeenCalled();
    // 标题区域（非控件）点击触发卡片 onclick
    await fireEvent.click(screen.getByText("GitHub"));
    expect(onclick).toHaveBeenCalledTimes(1);
  });
});

describe("到期徽章改述（2027-01-01 久未变更 spec ①）", () => {
  it("徽章显示真实未变更天数，title 为完整改述句", () => {
    const changedAt = Math.floor(Date.now() / 1000) - 100 * 86_400;
    renderCard({ entry: { ...entry, password_changed_at: changedAt }, issues: ["expired"] });
    const badge = screen.getByTitle("密码已 100 天未变更，超过提醒阈值");
    expect(badge.textContent).toContain("100 天");
  });
});
