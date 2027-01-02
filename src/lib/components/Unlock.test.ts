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

describe("Unlock 门面改造", () => {
  function readyUnlock() {
    mocks.helloEnabled.mockResolvedValue(true);
    mocks.getSettings.mockResolvedValue({ mfa_enabled: false });
  }

  it("0 门面场景为字形场（颗粒噪声移除）", async () => {
    renderUnlock();
    await screen.findByPlaceholderText("请输入主密码解锁");
    expect(document.querySelector(".unlock-scene .glyph-field")).toBeTruthy();
    expect(document.querySelector(".unlock-noise")).toBeNull();
  });

  it("1 生物识别就绪时 Touch ID 为主按钮且位于主密码输入之前", async () => {
    readyUnlock();
    renderUnlock();
    const btn = await screen.findByRole("button", { name: "生物识别解锁" });
    const input = await screen.findByPlaceholderText("请输入主密码解锁");
    expect(btn.compareDocumentPosition(input) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("2 MFA 或未就绪时不渲染 Touch ID 主按钮", async () => {
    const r1 = renderUnlock(); // helloEnabled=false（beforeEach 默认）
    await r1.findByPlaceholderText("请输入主密码解锁");
    expect(screen.queryByRole("button", { name: "生物识别解锁" })).toBeNull();
    r1.unmount();

    readyUnlock();
    mocks.getSettings.mockResolvedValue({ mfa_enabled: true });
    const r2 = renderUnlock();
    // 等 MFA 提示渲染（表单已就绪的强信号），再断言无生物识别主按钮——避免对首个渲染的空转断言
    await r2.findByText(/已开启双重验证/);
    expect(screen.queryAllByRole("button", { name: "生物识别解锁" }).length).toBe(0);
  });

  it("2b create 模式主按钮不因生物识别就绪降级", async () => {
    mocks.hasVault.mockResolvedValue(false);
    readyUnlock();
    renderUnlock();
    const btn = await screen.findByRole("button", { name: "创建并解锁" });
    expect(btn.className).toMatch(/btn-primary/);
    expect(btn.className).not.toMatch(/btn-secondary/);
  });

  it("3 create 模式输入即显示强度", async () => {
    mocks.hasVault.mockResolvedValue(false);
    const { container } = renderUnlock();
    const pw = await screen.findByPlaceholderText(/主密码（≥8 位）/);
    expect(container.querySelector(".strength-label")).toBeNull(); // 未输入时无强度条
    await typePassword(pw, "abc123");
    expect(container.querySelector(".strength-label")).toBeTruthy(); // StrengthMeter 现有类名
  });

  it("4 解锁失败后焦点回主密码输入框", async () => {
    readyUnlock();
    mocks.unlock.mockRejectedValueOnce("密码错误");
    renderUnlock();
    const pw = (await screen.findByPlaceholderText("请输入主密码解锁")) as HTMLInputElement;
    await typePassword(pw, "wrong-password");
    await fireEvent.click(screen.getByRole("button", { name: /^解锁$/ }));
    await screen.findByText("密码错误");
    // error 文案先于 catch 尾部的 focus() 渲染（中间隔 refreshStatus await），等待焦点落定
    await waitFor(() => expect(document.activeElement).toBe(pw));
  });

  it("5 CapsLock 开启显示提示", async () => {
    readyUnlock();
    renderUnlock();
    const pw = await screen.findByPlaceholderText("请输入主密码解锁");
    // jsdom 无法构造 CapsLock 修饰态：以带 getModifierState 的自定义事件对象派发（须冒泡到 form）
    await fireEvent(pw, Object.assign(new Event("keydown", { bubbles: true }), { getModifierState: () => true }));
    expect(await screen.findByText(/大写锁定/)).toBeTruthy();
    // M9：修饰态解除后提示消失
    await fireEvent(pw, Object.assign(new Event("keydown", { bubbles: true }), { getModifierState: () => false }));
    expect(screen.queryByText(/大写锁定/)).toBeNull();
  });

  it("6 危险操作与工具为文字链接且分行隔离", async () => {
    readyUnlock();
    renderUnlock();
    const danger = await screen.findByRole("button", { name: /忘记主密码/ });
    const tool = screen.getByRole("button", { name: "密码生成器" });
    expect(danger.closest("div")!).not.toBe(tool.closest("div")!);
    expect(danger.className).toMatch(/link-danger/);
  });
});
