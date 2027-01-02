// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Mock } from "vitest";
import Unlock from "./Unlock.svelte";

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
  Element.prototype.animate = (() => ({
    finished: Promise.resolve(), cancel() {}, commitStyles() {},
  })) as unknown as typeof Element.prototype.animate;
});

const mocks = vi.hoisted(() => ({
  hasVault: vi.fn(),
  createVault: vi.fn(),
  unlock: vi.fn(),
  unlockMfa: vi.fn(),
  unlockStatus: vi.fn(),
  helloEnabled: vi.fn(),
  helloUnlock: vi.fn(),
  getSettings: vi.fn(),
  recoverVault: vi.fn(),
}));
vi.mock("$lib/api", () => ({ api: mocks }));

/** 可手动结算的 Promise，用于观察「等待中」的界面状态 */
function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

let onUnlocked: Mock<() => void>;

function renderUnlock(extra: Record<string, unknown> = {}) {
  return render(Unlock, { onUnlocked, manualLock: true, ...extra });
}

function typePassword(input: HTMLElement, value: string) {
  return fireEvent.input(input, { target: { value } });
}

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  onUnlocked = vi.fn();
  mocks.hasVault.mockResolvedValue(true);
  mocks.unlockStatus.mockResolvedValue({ failed_attempts: 0, remaining_seconds: 0, remaining_attempts: 5 });
  mocks.helloEnabled.mockResolvedValue(false);
  mocks.getSettings.mockResolvedValue({ mfa_enabled: false });
});

describe("解锁阶段反馈（非阻塞）", () => {
  it("纯密码解锁等待期显示「正在解锁保险库」，输入与取消按钮保持可用", async () => {
    const d = deferred<void>();
    mocks.unlock.mockReturnValue(d.promise);
    renderUnlock();

    const input = await screen.findByPlaceholderText("请输入主密码解锁");
    await typePassword(input, "Master-9a8b");
    await fireEvent.click(screen.getByRole("button", { name: /^解锁$/ }));

    // 解密等待中：阶段提示可见，控件不被锁死
    expect(await screen.findByText(/正在解锁保险库/)).toBeTruthy();
    expect((input as HTMLInputElement).disabled).toBe(false);
    const back = screen.getByRole("button", { name: "忘记主密码？使用恢复码重置" });
    expect((back as HTMLButtonElement).disabled).toBe(false);

    d.resolve();
    await waitFor(() => expect(onUnlocked).toHaveBeenCalled());
    await waitFor(() => expect(screen.queryByText(/正在解锁保险库/)).toBeNull());
  });

  it("双重验证（MFA）等待期先显示「正在验证凭据」而非静默", async () => {
    mocks.getSettings.mockResolvedValue({ mfa_enabled: true });
    const d = deferred<void>();
    mocks.unlockMfa.mockReturnValue(d.promise);
    renderUnlock();

    const input = await screen.findByPlaceholderText("请输入主密码解锁");
    await typePassword(input, "Master-9a8b");
    await fireEvent.click(screen.getByRole("button", { name: "双重验证解锁" }));

    expect(await screen.findByText(/正在验证凭据/)).toBeTruthy();
    expect((input as HTMLInputElement).disabled).toBe(false);

    d.resolve();
    await waitFor(() => expect(onUnlocked).toHaveBeenCalled());
  });

  it("等待期间切走（取消）后，迟到的成功结果不得再触发解锁", async () => {
    const d = deferred<void>();
    mocks.unlock.mockReturnValue(d.promise);
    renderUnlock();

    const input = await screen.findByPlaceholderText("请输入主密码解锁");
    await typePassword(input, "Master-9a8b");
    await fireEvent.click(screen.getByRole("button", { name: /^解锁$/ }));
    await screen.findByText(/正在解锁保险库/);

    // 用户在等待中点了「取消」：切换到恢复码界面
    await fireEvent.click(screen.getByRole("button", { name: "忘记主密码？使用恢复码重置" }));
    expect(screen.getByPlaceholderText("XXXX XXXX XXXX XXXX")).toBeTruthy();

    // 迟到的解锁成功必须作废：不得解锁、不得跳转
    d.resolve();
    await new Promise((r) => setTimeout(r, 30));
    expect(onUnlocked).not.toHaveBeenCalled();
    // 仍停留在恢复码界面
    expect(screen.getByPlaceholderText("XXXX XXXX XXXX XXXX")).toBeTruthy();
  });
});

describe("锁定态生成器入口", () => {
  it("锁定态生成器入口：unlock 模式渲染按钮且点击上抛 onOpenGenerator", async () => {
    const onOpenGenerator = vi.fn();
    renderUnlock({ onOpenGenerator });
    // findByRole：onMount 异步拉取 hasVault 后表单才就绪（与本文件既有用例的 findBy 等待一致）
    await fireEvent.click(await screen.findByRole("button", { name: "密码生成器" }));
    expect(onOpenGenerator).toHaveBeenCalledTimes(1);
  });

  it("recover 模式不显示生成器入口", async () => {
    renderUnlock({ onOpenGenerator: vi.fn() });
    // findByRole：等待表单就绪后点「忘记主密码」切到 recover 模式
    await fireEvent.click(await screen.findByRole("button", { name: /忘记主密码/ }));
    expect(screen.queryByRole("button", { name: "密码生成器" })).toBeNull();
  });
});
