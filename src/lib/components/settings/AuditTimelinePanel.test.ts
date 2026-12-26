// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AuditEntryView } from "$lib/types";
import AuditTimelinePanel from "./AuditTimelinePanel.svelte";

const mocks = vi.hoisted(() => ({ auditTimeline: vi.fn() }));
vi.mock("$lib/api", () => ({ api: mocks }));

/** 与面板 PAGE_SIZE 一致（面板每次拉取的 limit） */
const PAGE_SIZE = 50;

function row(ts: number, action: string, category: string, detail: string): AuditEntryView {
  return { ts, action, category, detail };
}

beforeEach(() => {
  mocks.auditTimeline.mockReset();
});

describe("AuditTimelinePanel", () => {
  it("renders timeline rows with category filter", async () => {
    // 混合类别一页：session / failed / export / misc / 未知 action
    mocks.auditTimeline.mockResolvedValueOnce([
      row(1756000000, "unlock", "session", "指纹解锁成功"),
      row(1755900000, "unlock_failed", "failed", "主密码错误"),
      row(1755800000, "export_csv", "export", "导出 12 条"),
      row(1755700000, "sync_cert_trusted", "misc", "信任 NAS 自签证书"),
      row(1755650000, "change_master_password_failed", "failed", "旧密码不正确"),
      row(1755600000, "some_future_event", "misc", "未来新增动作"),
    ]);
    render(AuditTimelinePanel);

    // 各行渲染：已知 action 走中文映射，未知 action 显示原文
    expect(await screen.findByText("指纹解锁成功")).toBeTruthy();
    expect(screen.getByText("主密码错误")).toBeTruthy();
    expect(screen.getByText("导出 12 条")).toBeTruthy();
    expect(screen.getByText("信任 NAS 证书")).toBeTruthy();
    expect(screen.getByText("修改主密码失败")).toBeTruthy();
    expect(screen.getByText("some_future_event")).toBeTruthy();
    // 首拉不带类别、不带游标，limit 为页面大小
    expect(mocks.auditTimeline).toHaveBeenCalledWith(null, PAGE_SIZE, null);

    // 点「失败」芯片 → 以 category="failed" 服务端重拉（清空后重取，不带游标）
    mocks.auditTimeline.mockResolvedValueOnce([
      row(1755900000, "unlock_failed", "failed", "主密码错误"),
    ]);
    await fireEvent.click(screen.getByRole("button", { name: "失败" }));
    await waitFor(() => expect(mocks.auditTimeline).toHaveBeenLastCalledWith("failed", PAGE_SIZE, null));
    expect(await screen.findByText("主密码错误")).toBeTruthy();
    expect(screen.queryByText("指纹解锁成功")).toBeNull();
  });

  it("failed rows are highlighted", async () => {
    mocks.auditTimeline.mockResolvedValueOnce([
      row(1756000000, "unlock", "session", "指纹解锁成功"),
      row(1755900000, "unlock_failed", "failed", "主密码错误"),
    ]);
    render(AuditTimelinePanel);
    await screen.findByText("主密码错误");
    const failedRow = screen.getByText("主密码错误").closest("li");
    const normalRow = screen.getByText("指纹解锁成功").closest("li");
    expect(failedRow?.classList.contains("audit-failed")).toBe(true);
    expect(normalRow?.classList.contains("audit-failed")).toBe(false);
  });

  it("load more passes before_ts cursor and hides when category is exhausted", async () => {
    const base = 1756000000;
    const page1 = Array.from({ length: PAGE_SIZE }, (_, i) => row(base - i, "unlock", "session", `第 ${i} 条`));
    mocks.auditTimeline.mockResolvedValueOnce(page1);
    render(AuditTimelinePanel);
    expect(await screen.findByText("第 0 条")).toBeTruthy();

    // 满额一页 → 「加载更多」在场；点击后以本页最后一条 ts 作 before_ts 追加
    const more = screen.getByRole("button", { name: "加载更多" });
    const lastTs = page1[PAGE_SIZE - 1].ts;
    const page2 = [
      row(lastTs - 1, "unlock_failed", "failed", "补页失败行"),
      row(lastTs - 2, "lock", "session", "补页锁定"),
    ];
    mocks.auditTimeline.mockResolvedValueOnce(page2);
    await fireEvent.click(more);
    await waitFor(() => expect(mocks.auditTimeline).toHaveBeenLastCalledWith(null, PAGE_SIZE, lastTs));
    expect(await screen.findByText("补页失败行")).toBeTruthy();

    // 返回行数 < limit → 类别耗尽，按钮隐藏
    await waitFor(() => expect(screen.queryByRole("button", { name: "加载更多" })).toBeNull());
  });

  it("discards stale responses when switching categories while a request is in flight", async () => {
    // 三个请求全部挂起，手动控制到达顺序：新类别响应先到，旧类别响应后到（乱序）
    const pending: ((rows: AuditEntryView[]) => void)[] = [];
    mocks.auditTimeline.mockImplementation(() => new Promise((res) => { pending.push(res); }));
    render(AuditTimelinePanel); // 请求 1：全部
    await fireEvent.click(screen.getByRole("button", { name: "失败" })); // 请求 2
    await fireEvent.click(screen.getByRole("button", { name: "导出" })); // 请求 3（最终类别）
    expect(mocks.auditTimeline).toHaveBeenCalledTimes(3);
    expect(mocks.auditTimeline).toHaveBeenLastCalledWith("export", PAGE_SIZE, null);

    // 最新请求先返回并渲染
    pending[2]([row(1755800000, "export_csv", "export", "导出页")]);
    expect(await screen.findByText("导出页")).toBeTruthy();

    // 之后旧类别响应（首页 + 失败页）才迟到 → 必须整体丢弃，不得覆盖列表
    pending[0]([row(1756000000, "unlock", "session", "迟到的全部页")]);
    pending[1]([row(1755900000, "unlock_failed", "failed", "迟到的失败页")]);
    await waitFor(() => expect(mocks.auditTimeline).toHaveBeenCalledTimes(3));
    expect(screen.getByText("导出页")).toBeTruthy();
    expect(screen.queryByText("迟到的全部页")).toBeNull();
    expect(screen.queryByText("迟到的失败页")).toBeNull();
  });

  it("keeps loaded rows and shows the error separately when load more fails", async () => {
    const base = 1756000000;
    const page1 = Array.from({ length: PAGE_SIZE }, (_, i) => row(base - i, "unlock", "session", `行 ${i}`));
    mocks.auditTimeline.mockResolvedValueOnce(page1);
    render(AuditTimelinePanel);
    expect(await screen.findByText("行 0")).toBeTruthy();

    mocks.auditTimeline.mockRejectedValueOnce("读取审计文件失败");
    await fireEvent.click(screen.getByRole("button", { name: "加载更多" }));
    // 错误单独展示，已加载列表不丢、按钮仍在场可重试
    expect(await screen.findByText("读取审计文件失败")).toBeTruthy();
    expect(screen.getByText("行 0")).toBeTruthy();
    expect(screen.getByText(`行 ${PAGE_SIZE - 1}`)).toBeTruthy();
    expect(screen.getByRole("button", { name: "加载更多" })).toBeTruthy();
  });
});
