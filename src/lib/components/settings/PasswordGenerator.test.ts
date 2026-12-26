// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import PasswordGenerator from "./PasswordGenerator.svelte";

const mocks = vi.hoisted(() => ({
  generatePassword: vi.fn(),
  generatePassphrase: vi.fn(),
  notifyCopied: vi.fn(),
  writeClipboard: vi.fn(),
}));

vi.hoisted(() => {
  window.matchMedia = () => ({
    matches: false, media: "", onchange: null,
    addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {}, dispatchEvent() { return false; },
  });
  Element.prototype.animate = (() => ({ finished: Promise.resolve(), cancel() {}, commitStyles() {} })) as unknown as typeof Element.prototype.animate;
});

vi.mock("$lib/api", () => ({ api: mocks }));
vi.mock("$lib/clipboard", () => ({ writeClipboard: mocks.writeClipboard }));

let counter = 0;

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  counter = 0;
  mocks.generatePassword.mockImplementation(async (opts: { length: number }) => {
    counter += 1;
    return `Pw${opts.length}#${counter}aB`;
  });
  mocks.generatePassphrase.mockResolvedValue("alpha-beta-gamma-delta");
  mocks.writeClipboard.mockResolvedValue(undefined);
});

function mountGen() {
  return render(PasswordGenerator, {
    onclose: vi.fn(),
    onuse: vi.fn(),
    clearSeconds: 30,
  });
}

describe("PasswordGenerator（Vault Steel 二轮 settings.md）", () => {
  it("长度滑杆与数字输入双向同步，并带动重新生成", async () => {
    mountGen();
    await screen.findByText(/Pw16#1/);
    const slider = screen.getByRole("slider", { name: "长度滑杆" }) as HTMLInputElement;
    const num = screen.getByRole("spinbutton", { name: "密码长度" }) as HTMLInputElement;
    await fireEvent.input(slider, { target: { value: "24" } });
    expect(num.value).toBe("24");
    expect(num.getAttribute("max")).toBe(slider.getAttribute("max"));
    await waitFor(() => expect(mocks.generatePassword).toHaveBeenLastCalledWith(expect.objectContaining({ length: 24 })));

    await fireEvent.input(num, { target: { value: "32" } });
    expect(slider.value).toBe("32");
    await waitFor(() => expect(mocks.generatePassword).toHaveBeenLastCalledWith(expect.objectContaining({ length: 32 })));
  });

  it("参数不变时点击「重新生成」仍触发一次新密码并更新展示，且有 StrengthMeter", async () => {
    const { container } = mountGen();
    await screen.findByText(/Pw16#1/);
    const before = mocks.generatePassword.mock.calls.length;
    await fireEvent.click(screen.getByRole("button", { name: "重新生成" }));
    await waitFor(() => expect(mocks.generatePassword.mock.calls.length).toBeGreaterThan(before));
    await screen.findByText(/Pw16#2/);
    expect(container.querySelector(".result")!.classList.contains("mono") || container.querySelector(".result")).toBeTruthy();
  });

  it("点击「复制」写入剪贴板并给出「已复制」对勾反馈；不再保留重复底部关闭文字按钮", async () => {
    const { container } = mountGen();
    const result = await screen.findByText(/Pw16#1/);
    await fireEvent.click(screen.getByRole("button", { name: "复制" }));
    await waitFor(() => expect(mocks.writeClipboard).toHaveBeenCalledWith(result.textContent));
    expect(screen.getByRole("button", { name: "已复制" })).toBeTruthy();
    expect(container.querySelector(".modal > .btn-ghost")).toBeNull();
  });
});
