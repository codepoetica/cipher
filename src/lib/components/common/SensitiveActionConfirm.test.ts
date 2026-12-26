// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import SensitiveActionConfirm from "./SensitiveActionConfirm.svelte";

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
  requestSensitiveFallback: vi.fn(),
}));
vi.mock("$lib/api", () => ({ api: mocks }));

const MASTER_PW = "Master-9a8b";

function renderConfirm(action = "copy_password") {
  const onAuthorized = vi.fn();
  const onCancel = vi.fn();
  const result = render(SensitiveActionConfirm, { action, onAuthorized, onCancel });
  return { ...result, onAuthorized, onCancel };
}

beforeEach(() => {
  mocks.requestSensitiveFallback.mockReset();
});

describe("SensitiveActionConfirm 主密码回退确认框", () => {
  it("确认成功：签发令牌只经 onAuthorized 交给重试动作，输入即刻清空", async () => {
    mocks.requestSensitiveFallback.mockResolvedValue("opaque-token-xyz");
    const { onAuthorized, onCancel } = renderConfirm("copy_password");

    const input = screen.getByLabelText("主密码");
    await fireEvent.input(input, { target: { value: MASTER_PW } });
    await fireEvent.click(screen.getByRole("button", { name: "验证并继续" }));

    await waitFor(() =>
      expect(mocks.requestSensitiveFallback).toHaveBeenCalledWith("copy_password", MASTER_PW),
    );
    await waitFor(() => expect(onAuthorized).toHaveBeenCalledTimes(1));
    // 令牌只出现在授权回调里（重试动作），不得再以任何形式回显
    expect(onAuthorized).toHaveBeenCalledWith("opaque-token-xyz");
    expect((input as HTMLInputElement).value).toBe("");
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("取消：清空密码字段且不发起任何 API 请求", async () => {
    const { onAuthorized, onCancel } = renderConfirm();

    const input = screen.getByLabelText("主密码");
    await fireEvent.input(input, { target: { value: MASTER_PW } });
    await fireEvent.click(screen.getByTitle("关闭"));

    await waitFor(() => expect(onCancel).toHaveBeenCalledTimes(1));
    expect(mocks.requestSensitiveFallback).not.toHaveBeenCalled();
    expect(onAuthorized).not.toHaveBeenCalled();
    expect((input as HTMLInputElement).value).toBe("");
  });

  it("空输入时提交按钮不可用，不产生 API 调用", async () => {
    const { onAuthorized } = renderConfirm();
    const submit = screen.getByRole("button", { name: "验证并继续" }) as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    await fireEvent.click(submit);
    await new Promise((r) => setTimeout(r, 10));
    expect(mocks.requestSensitiveFallback).not.toHaveBeenCalled();
    expect(onAuthorized).not.toHaveBeenCalled();
  });

  it("主密码错误：仅显示后端拒绝信息，绝不回显输入内容，可重试", async () => {
    mocks.requestSensitiveFallback.mockRejectedValueOnce("主密码不正确");
    mocks.requestSensitiveFallback.mockResolvedValueOnce("token-after-retry");
    const { onAuthorized } = renderConfirm("reveal_password");

    const input = screen.getByLabelText("主密码");
    await fireEvent.input(input, { target: { value: MASTER_PW } });
    await fireEvent.click(screen.getByRole("button", { name: "验证并继续" }));
    expect(await screen.findByText("主密码不正确")).toBeTruthy();
    // 输入内容不得被当成错误信息回显到 DOM
    expect(screen.queryByText(MASTER_PW)).toBeNull();
    expect(onAuthorized).not.toHaveBeenCalled();

    await fireEvent.input(input, { target: { value: MASTER_PW } });
    await fireEvent.click(screen.getByRole("button", { name: "验证并继续" }));
    await waitFor(() => expect(onAuthorized).toHaveBeenCalledWith("token-after-retry"));
  });

  it("卸载即清理：unmount 不触发任何回调，不留请求在途副作用", async () => {
    const { unmount, onAuthorized, onCancel } = renderConfirm();
    const input = screen.getByLabelText("主密码");
    await fireEvent.input(input, { target: { value: MASTER_PW } });
    unmount();
    await new Promise((r) => setTimeout(r, 10));
    expect(onAuthorized).not.toHaveBeenCalled();
    expect(onCancel).not.toHaveBeenCalled();
    expect(mocks.requestSensitiveFallback).not.toHaveBeenCalled();
  });
});
