// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { OffsiteConfigView, OffsiteStatusView } from "$lib/types";
import OffsitePanel from "./OffsitePanel.svelte";

const mocks = vi.hoisted(() => ({
  offsiteGetConfig: vi.fn(),
  offsiteSetConfig: vi.fn(),
  offsiteTest: vi.fn(),
  offsitePushNow: vi.fn(),
  offsiteStatus: vi.fn(),
}));
vi.mock("$lib/api", () => ({ api: mocks }));

const CONFIG: OffsiteConfigView = {
  url: "https://nas.local:5006/webdav/cipher",
  username: "admin",
  has_password: true,
  pinned_cert_sha256: null,
};
const STATUS: OffsiteStatusView = { configured: true, last_push_at: 0, last_error: null };
const PUSHED_AT = 1_700_000_000;

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  mocks.offsiteGetConfig.mockResolvedValue({ ...CONFIG });
  mocks.offsiteStatus.mockResolvedValue({ ...STATUS });
  mocks.offsiteSetConfig.mockResolvedValue(undefined);
  mocks.offsiteTest.mockResolvedValue(undefined);
  mocks.offsitePushNow.mockResolvedValue(undefined);
});

describe("OffsitePanel 异地备份设置面板（2026-08-28 Task 2）", () => {
  it("renders config form and status without banner", async () => {
    // 侧车有真实结果：上次推送时间 + 最近错误（覆盖 OffsitePanel 状态行两分支）
    mocks.offsiteStatus.mockResolvedValue({
      configured: true,
      last_push_at: PUSHED_AT,
      last_error: "远端清理 2 项失败，近期将自动重试",
    });
    render(OffsitePanel);

    // 表单回填非秘密字段（地址/用户名）；密码后端绝不回传，输入框保持为空
    expect(await screen.findByDisplayValue(CONFIG.url)).toBeTruthy();
    expect(await screen.findByDisplayValue(CONFIG.username)).toBeTruthy();
    const password = screen.getByLabelText("密码") as HTMLInputElement;
    expect(password.value).toBe(""); // 密码不回显
    expect(password.placeholder).toContain("留空保持原值");
    expect(screen.getByLabelText(/证书/)).toBeTruthy(); // PEM 粘贴区存在

    // 状态行：上次推送格式化时间 + 最近错误文案
    const pushLine = await screen.findByText(/上次推送：/);
    expect(pushLine.textContent).toContain(new Date(PUSHED_AT * 1000).toLocaleString("zh-CN"));
    expect(await screen.findByText(/最近错误：远端清理 2 项失败，近期将自动重试/)).toBeTruthy();

    // 挂载后不弹任何 role=alert 横幅（「最近错误」是内联 hint 状态行，不算告警）
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("test connection surfaces classify errors inline", async () => {
    mocks.offsiteTest.mockRejectedValue("远端拒绝：401 Unauthorized");
    render(OffsitePanel);
    await screen.findByDisplayValue(CONFIG.url); // 等挂载回填完成

    await fireEvent.click(screen.getByRole("button", { name: "测试连接" }));

    // 错误内联展示（role=alert），密码/证书留空 = 复用已存值
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("远端拒绝：401 Unauthorized");
    expect(mocks.offsiteTest).toHaveBeenCalledWith(CONFIG.url, CONFIG.username, "", "");
  });

  it("push now calls api and refreshes status", async () => {
    const pushedAt = 1_700_000_000;
    mocks.offsiteStatus
      .mockResolvedValueOnce({ ...STATUS }) // 挂载：从未推送
      .mockResolvedValueOnce({ configured: true, last_push_at: pushedAt, last_error: null }); // 推送后刷新
    render(OffsitePanel);
    await screen.findByText(/上次推送：从未推送/);

    await fireEvent.click(screen.getByRole("button", { name: "立即推送" }));

    await waitFor(() => expect(mocks.offsitePushNow).toHaveBeenCalledTimes(1));
    await waitFor(() =>
      expect(screen.getByText(/上次推送：/).textContent).toContain(
        new Date(pushedAt * 1000).toLocaleString("zh-CN"),
      ),
    );
    expect(mocks.offsiteStatus).toHaveBeenCalledTimes(2); // 状态确实刷新过
  });

  it("save trims pasted PEM and clears secret inputs after success", async () => {
    render(OffsitePanel);
    await screen.findByDisplayValue(CONFIG.url);

    // 粘贴带首尾空白的 PEM：保存时 trim 后上送；密码留空 = 后端保持原值
    await fireEvent.input(screen.getByLabelText(/证书/), {
      target: { value: "  \n  -----BEGIN CERTIFICATE-----x  \n " },
    });
    await fireEvent.click(screen.getByRole("button", { name: "保存配置" }));

    await waitFor(() =>
      expect(mocks.offsiteSetConfig).toHaveBeenCalledWith(
        CONFIG.url,
        CONFIG.username,
        "",
        "-----BEGIN CERTIFICATE-----x",
      ),
    );
    // 明文用毕即清，不留输入框
    expect((screen.getByLabelText("密码") as HTMLInputElement).value).toBe("");
    expect((screen.getByLabelText(/证书/) as HTMLTextAreaElement).value).toBe("");
  });
});
