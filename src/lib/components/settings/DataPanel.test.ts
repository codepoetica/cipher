// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import DataPanel from "./DataPanel.svelte";

const mocks = vi.hoisted(() => {
  const names = [
    "getVaultPath", "backupInfo", "importParseFile", "importConfirm", "exportCsvFile", "exportJsonFile",
    "exportHtmlFile", "exportEncryptedBackup", "importEncryptedBackup",
    "syncStatus", "syncGetConfig", "offsiteGetConfig", "offsiteStatus",
  ];
  const api: Record<string, ReturnType<typeof vi.fn>> = {};
  for (const n of names) api[n] = vi.fn();
  return api;
});
vi.mock("$lib/api", () => ({ api: mocks }));
vi.mock("$lib/platform", () => ({ isMobile: false }));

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
  mocks.getVaultPath.mockResolvedValue("/tmp/vault.enc");
  mocks.backupInfo.mockResolvedValue(["/tmp/backups", 3]);
  mocks.syncStatus.mockResolvedValue({ configured: false, phase: "normal", last_sync_at: 0, last_error: null, conflict_flag: false, remote_size: null });
  mocks.syncGetConfig.mockResolvedValue(null);
  mocks.offsiteGetConfig.mockResolvedValue(null);
  mocks.offsiteStatus.mockResolvedValue({ configured: false, last_push_at: 0, last_error: null });
  mocks.importParseFile.mockResolvedValue({ total: 1, rows: [{ title: "GitHub", username: "alice", url: "https://github.com", category: "" }] });
});

describe("DataPanel 数据管理", () => {
  it("挂载显示保险库路径与备份信息", async () => {
    render(DataPanel);
    expect(await screen.findByText(/\/tmp\/vault\.enc/)).toBeTruthy();
    expect(await screen.findByText(/已保留 3 份/)).toBeTruthy();
  });

  it("点击「导入…」打开预览 modal", async () => {
    render(DataPanel);
    await fireEvent.click(screen.getByRole("button", { name: /导入/ }));
    expect(await screen.findByText(/导入预览（1 条）/)).toBeTruthy();
    expect(mocks.importParseFile).toHaveBeenCalled();
  });
});
