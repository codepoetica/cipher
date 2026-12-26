// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ImportPreviewModal from "./ImportPreviewModal.svelte";

const mocks = vi.hoisted(() => {
  const api: Record<string, ReturnType<typeof vi.fn>> = {};
  for (const n of ["importParseFile", "importConfirm"]) api[n] = vi.fn();
  return api;
});
vi.mock("$lib/api", () => ({ api: mocks }));

vi.hoisted(() => {
  window.matchMedia = () => ({
    matches: false, media: "", onchange: null,
    addListener: vi.fn(), removeListener: vi.fn(),
    addEventListener: vi.fn(), removeEventListener: vi.fn(), dispatchEvent: vi.fn(),
  });
  Element.prototype.animate = (() => ({
    finished: Promise.resolve(), cancel() {}, commitStyles() {},
  })) as unknown as typeof Element.prototype.animate;
});

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  mocks.importParseFile.mockResolvedValue({
    total: 2,
    rows: [
      { title: "GitHub", username: "alice", url: "https://github.com", category: "工作" },
      { title: "Amazon", username: "bob", url: "https://amazon.com", category: "" },
    ],
  });
  mocks.importConfirm.mockResolvedValue(1);
});

describe("ImportPreviewModal", () => {
  it("加载预览并默认全选，确认时传全部索引", async () => {
    const onImported = vi.fn();
    render(ImportPreviewModal, { onclose: vi.fn(), onImported });
    expect(await screen.findByText(/导入预览（2 条）/)).toBeTruthy();
    expect(screen.getByText("GitHub")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: /导入 \(2\)/ }));
    await waitFor(() => expect(mocks.importConfirm).toHaveBeenCalledWith([0, 1]));
    await waitFor(() => expect(onImported).toHaveBeenCalledWith(1));
  });

  it("取消一项后只导入剩余项", async () => {
    render(ImportPreviewModal, { onclose: vi.fn(), onImported: vi.fn() });
    await screen.findByText("GitHub");
    const boxes = screen.getAllByRole("checkbox");
    // boxes[0]=全选, boxes[1]=GitHub, boxes[2]=Amazon
    await fireEvent.click(boxes[2]); // 取消 Amazon
    await fireEvent.click(screen.getByRole("button", { name: /导入 \(1\)/ }));
    await waitFor(() => expect(mocks.importConfirm).toHaveBeenCalledWith([0]));
  });

  it("解析失败显示错误态", async () => {
    mocks.importParseFile.mockRejectedValue("无法识别的 JSON 格式");
    render(ImportPreviewModal, { onclose: vi.fn(), onImported: vi.fn() });
    expect(await screen.findByText("导入失败")).toBeTruthy();
    expect(screen.getByText("无法识别的 JSON 格式")).toBeTruthy();
  });
});
