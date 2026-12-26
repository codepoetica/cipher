// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Entry, SafeEntry } from "$lib/types";
import EntryDetail from "$lib/components/entry/EntryDetail.svelte";
import { BIOMETRIC_ERROR_PREFIX } from "$lib/components/common/sensitive-action";

vi.hoisted(() => {
  window.matchMedia = (query: string) => ({
    // 本套件声明 prefers-reduced-motion：ConfirmModal 的 out:fade 时长归零，
    // 避免 jsdom 下无真实动画引擎导致离场节点悬挂（无安全语义影响）
    matches: query.includes("prefers-reduced-motion"),
    media: query,
    onchange: null,
    addListener() {},
    removeListener() {},
    addEventListener() {},
    removeEventListener() {},
    dispatchEvent() { return false; },
  });
  // jsdom 未实现 Web Animations API（ConfirmModal 入场动画用）
  Element.prototype.animate = (() => ({
    finished: Promise.resolve(), cancel() {}, commitStyles() {},
  })) as unknown as typeof Element.prototype.animate;
});

const mocks = vi.hoisted(() => ({
  getEntry: vi.fn(),
  updateEntry: vi.fn(),
  entryHistory: vi.fn(),
  getTotpCode: vi.fn(),
  revealPassword: vi.fn(),
  copyPassword: vi.fn(),
  copyUsername: vi.fn(),
  copyTotp: vi.fn(),
  touchUsed: vi.fn(),
  notifyCopied: vi.fn(),
}));
vi.mock("$lib/api", () => ({ api: mocks }));

vi.mock("$lib/game/game-store.svelte.ts", () => ({
  gameStore: { record: vi.fn(), subscribe: vi.fn(), init: vi.fn(), openGallery: vi.fn(), closeGallery: vi.fn() },
}));
vi.mock("$lib/pet/pet-store.svelte.ts", () => ({
  petStore: { feed: vi.fn(), touch: vi.fn(), syncHealth: vi.fn(), closePanel: vi.fn(), togglePanel: vi.fn(), rewardXp: vi.fn() },
}));

const safeEntry: SafeEntry = {
  id: "x", title: "GitHub", username: "me@example.com", url: "https://github.com", notes: "",
  entry_type: "login", created_at: 0, updated_at: 0, last_used_at: 0,
  password_changed_at: 0, deleted_at: null, favorite: false, categories: [], custom_fields: [],
  passkeys: [], password_history: [], has_totp: true,
};

/** 后端持有的完整条目：真实密码 + TOTP 配置 + 密码型自定义字段 */
const fullEntry: Entry = {
  ...safeEntry,
  password: "current-secret",
  totp_secret: "JBSWY3DPEHPK3PXP",
  deleted_at: null,
  custom_fields: [
    { label: "卡号", value: "6222-0000-1234", field_type: "password" },
    { label: "邮箱", value: "me@example.com", field_type: "text" },
  ],
};

function renderDetail() {
  return render(EntryDetail, {
    entry: safeEntry,
    onclose: vi.fn(),
    onEdit: vi.fn(),
    onCopy: vi.fn(),
    onUpdated: vi.fn(),
  });
}

beforeEach(() => {
  mocks.getEntry.mockReset().mockResolvedValue(fullEntry);
  mocks.updateEntry.mockReset().mockResolvedValue(undefined);
  mocks.entryHistory.mockReset().mockResolvedValue([{ password: "old-password", changed_at: 100 }]);
  mocks.getTotpCode.mockReset().mockResolvedValue("123456");
  mocks.revealPassword.mockReset().mockResolvedValue("current-secret");
});

describe("EntryDetail 写路径（V-44 回归）", () => {
  it("恢复历史密码：载荷来自 getEntry 的完整 Entry，TOTP 与密码型自定义字段原样保留", async () => {
    renderDetail();
    await fireEvent.click(await screen.findByTitle("恢复此密码"));
    await fireEvent.click(await screen.findByText("恢复"));

    expect(mocks.getEntry).toHaveBeenCalledWith("x", null);
    expect(mocks.updateEntry).toHaveBeenCalledTimes(1);
    const payload = mocks.updateEntry.mock.calls[0][0] as Entry;
    expect(payload.password).toBe("old-password");
    expect(payload.totp_secret).toBe("JBSWY3DPEHPK3PXP");
    expect(payload.custom_fields).toEqual(fullEntry.custom_fields);
    expect(payload.passkeys).toEqual([]);
  });

  it("恢复成功后的历史刷新走回退确认：生物门拒绝并取消时，不得把成功恢复倒挂为失败（审查 F-I1）", async () => {
    // 挂载期的历史预载属被动加载（豁免接线），正常返回；恢复成功后的刷新才是交互调用：
    // entry_history 门生物验证被拒 → 弹主密码回退确认 → 用户取消
    mocks.entryHistory
      .mockResolvedValueOnce([{ password: "old-password", changed_at: 100 }])
      .mockRejectedValueOnce(`${BIOMETRIC_ERROR_PREFIX}身份验证未通过`);
    renderDetail();
    await fireEvent.click(await screen.findByTitle("恢复此密码"));
    await fireEvent.click(await screen.findByText("恢复"));

    // 默认装配弹出真实确认框；在框内点「取消」
    const notice = await screen.findByText(/生物识别不可用或已取消/);
    const fallbackModal = notice.closest(".sa-modal") as HTMLElement;
    expect(fallbackModal).toBeTruthy();
    await fireEvent.click(within(fallbackModal).getByRole("button", { name: "取消" }));

    // 历史刷新确实经执行器发起过（首呼无令牌）
    await waitFor(() => expect(mocks.entryHistory).toHaveBeenCalledWith("x", null));
    // 成败倒挂修复：恢复本身已成功——更新恰好一次、错误提示从未出现、两层弹窗都已关闭
    expect(mocks.updateEntry).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("恢复失败，请重试")).toBeNull();
    await waitFor(() => {
      expect(screen.queryByText(/生物识别不可用/)).toBeNull(); // 回退确认框已卸载
      expect(screen.queryByText("恢复旧密码")).toBeNull();     // 确认弹层已关闭
    });
  });

  it("新增 Passkey：在完整 Entry 的既有 passkeys 之上追加", async () => {
    mocks.getEntry.mockResolvedValue({
      ...fullEntry,
      passkeys: [{ credential_id: "existing", rp_id: "github.com", rp_name: null, user_handle: "", public_key: "", created_at: 1, last_used_at: 0 }],
    });
    renderDetail();
    await fireEvent.click(screen.getByTitle("添加密钥"));
    const inputs = screen.getAllByRole("textbox");
    await fireEvent.input(inputs[0], { target: { value: "new-cred" } });
    await fireEvent.input(inputs[1], { target: { value: "example.com" } });
    await fireEvent.click(screen.getByText("保存密钥"));

    expect(mocks.updateEntry).toHaveBeenCalledTimes(1);
    const payload = mocks.updateEntry.mock.calls[0][0] as Entry;
    expect((payload.passkeys ?? []).map((p) => p.credential_id)).toEqual(["existing", "new-cred"]);
    expect(payload.totp_secret).toBe("JBSWY3DPEHPK3PXP");
  });
});

describe("EntryDetail 弹窗页脚与时间排版（Vault Steel 二轮）", () => {
  it("页脚独立于滚动区、密码时间类名正确、日期按 YYYY-MM-DD HH:mm 分组展示", () => {
    const { container } = render(EntryDetail, {
      entry: { ...safeEntry, created_at: 1700000000, updated_at: 1700003600 },
      onclose: vi.fn(),
      onEdit: vi.fn(),
      onCopy: vi.fn(),
      onUpdated: vi.fn(),
    });
    const scroll = container.querySelector(".detail-scroll")!;
    const foot = container.querySelector(".detail-foot")!;
    expect(scroll).not.toBeNull();
    expect(foot).not.toBeNull();
    expect(scroll.contains(foot)).toBe(false);
    expect(foot.parentElement).toBe(container.querySelector(".detail-modal"));
    expect(container.querySelector(".detail-pw-head .detail-pw-time")).not.toBeNull();
    const dates = container.querySelector(".detail-dates");
    expect(dates).not.toBeNull();
    expect(dates!.querySelector(".detail-date-val")!.textContent).toMatch(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/);
  });
});
