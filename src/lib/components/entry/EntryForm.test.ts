// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Entry, KeySecretView } from "$lib/types";
import EntryForm from "$lib/components/entry/EntryForm.svelte";

const mocks = vi.hoisted(() => ({
  keyParse: vi.fn(),
  createEntry: vi.fn(),
  updateEntry: vi.fn(),
  entryHistory: vi.fn(),
  duplicateSiblings: vi.fn(),
  keyRemove: vi.fn(),
  notifyCopied: vi.fn(),
}));

vi.hoisted(() => {
  // EntryForm 挂载即读 prefersReducedMotion（svelte/motion → matchMedia），jsdom 无此 API
  window.matchMedia = () => ({
    matches: false, media: "", onchange: null,
    addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {},
    dispatchEvent() { return false; },
  });
});

vi.mock("$lib/api", () => ({ api: mocks }));
// 复制公钥等剪贴板动作走统一工具，mock 掉避免 jsdom 剪贴板缺失
vi.mock("$lib/clipboard", () => ({ writeClipboard: vi.fn().mockResolvedValue(undefined) }));

/** 测试用 OpenSSH 私钥文本（仅为断言回传用，无需真实可解析——解析在后端） */
const KEY_TEXT = "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAAAAAAAAAA\n-----END OPENSSH PRIVATE KEY-----\n";
/** key_parse 成功视图（后端 KeyParseView：含一次性 blob，绝不渲染） */
const PARSED = {
  format: "ssh",
  algo: "ssh-ed25519",
  fingerprint: "SHA256:AbCdEfGh12345678",
  public_key: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5 cipher-test",
  comment: "cipher-test",
  private_blob: "QUJDREVGRw==",
};

function editingWithKey(key: KeySecretView): Entry {
  return {
    id: "entry-1", title: "服务器", username: "deploy", password: "pw", url: "", notes: "",
    entry_type: "login", categories: [], created_at: 0, updated_at: 0, totp_secret: null,
    password_changed_at: 0, password_history: [], last_used_at: 0, favorite: false,
    deleted_at: null, custom_fields: [], key,
  };
}

function mountForm(props: Record<string, unknown> = {}) {
  return render(EntryForm, {
    props: {
      editing: null,
      categories: [],
      initialPassword: null,
      onclose: vi.fn(),
      onsaved: vi.fn(),
      clearSeconds: 30,
      ...props,
    },
  });
}

beforeEach(() => {
  for (const fn of Object.values(mocks)) fn.mockReset();
  // jsdom 无 Web Animations：确认弹层的过渡需要 element.animate
  Object.defineProperty(Element.prototype, "animate", { configurable: true, value: () => ({ cancel() {} }) });
  mocks.entryHistory.mockResolvedValue([]);
  mocks.duplicateSiblings.mockResolvedValue([]);
  mocks.keyRemove.mockResolvedValue(undefined);
});

describe("密钥导入流（Task 2：粘贴 → keyParse → 预览 → 确认写入 entry.key）", () => {
  it("import flow parses and previews before save", async () => {
    const onsaved = vi.fn();
    mocks.keyParse.mockResolvedValue({ ...PARSED });
    mocks.createEntry.mockResolvedValue({ id: "new-1", key: null });
    mountForm({ onsaved });

    // 填标题（新建条目的最低校验）
    await fireEvent.input(screen.getByPlaceholderText("如 GitHub"), { target: { value: "服务器" } });
    // 粘贴私钥文本并解析
    await fireEvent.input(screen.getByPlaceholderText(/粘贴 OpenSSH 私钥/), { target: { value: KEY_TEXT } });
    await fireEvent.click(screen.getByRole("button", { name: "解析" }));

    // keyParse 被调（口令留空 → null，仅出向）
    await waitFor(() => expect(mocks.keyParse).toHaveBeenCalledWith(KEY_TEXT, null));
    // 预览算法/指纹/注释
    await waitFor(() => expect(screen.getByText("ssh-ed25519")).toBeTruthy());
    expect(screen.getByText(/SHA256:AbCdEfGh12345678/)).toBeTruthy();
    expect(screen.getByText(/cipher-test/)).toBeTruthy();
    // private_blob 绝不渲染
    expect(screen.queryByText(PARSED.private_blob)).toBeNull();

    // 保存（审查 I1）：一次性 create_entry（载荷直接含 key），绝无第二段 update——
    // 两段写非原子，失败会留下「已建未挂」的重复条目
    await fireEvent.click(screen.getByRole("button", { name: "保存" }));
    await waitFor(() => expect(mocks.createEntry).toHaveBeenCalledTimes(1));
    expect(mocks.updateEntry).not.toHaveBeenCalled();
    const payload = mocks.createEntry.mock.calls[0][0] as Entry;
    expect(payload.key).toMatchObject({ algo: "ssh-ed25519", private_blob: PARSED.private_blob });
    expect(onsaved).toHaveBeenCalled();
  });

  it("带口令键解析时口令仅出向：传入 keyParse 后即刻清空输入框", async () => {
    mocks.keyParse.mockResolvedValue({ ...PARSED });
    mocks.createEntry.mockResolvedValue({ id: "new-1" });
    mountForm();

    await fireEvent.input(screen.getByPlaceholderText("如 GitHub"), { target: { value: "服务器" } });
    await fireEvent.input(screen.getByPlaceholderText(/粘贴 OpenSSH 私钥/), { target: { value: KEY_TEXT } });
    const pass = screen.getByLabelText("私钥口令");
    await fireEvent.input(pass, { target: { value: "testpass" } });
    await fireEvent.click(screen.getByRole("button", { name: "解析" }));

    await waitFor(() => expect(mocks.keyParse).toHaveBeenCalledWith(KEY_TEXT, "testpass"));
    // 解析完成后输入态（含口令框）整体切换为预览态：口令不留存于 DOM，仅出向
    await waitFor(() => expect(screen.queryByLabelText("私钥口令")).toBeNull());
    expect(mocks.keyParse).toHaveBeenCalledTimes(1); // 绝无二次携带口令的调用
  });

  it("解析错误（如超 64KB）内联展示且不产生预览", async () => {
    mocks.keyParse.mockRejectedValue("私钥超过 64KB 上限");
    mountForm();

    await fireEvent.input(screen.getByPlaceholderText(/粘贴 OpenSSH 私钥/), { target: { value: KEY_TEXT } });
    await fireEvent.click(screen.getByRole("button", { name: "解析" }));

    await waitFor(() => expect(screen.getByText("私钥超过 64KB 上限")).toBeTruthy());
    // 无预览态：保存只走 create，绝不携带 key
    await fireEvent.input(screen.getByPlaceholderText("如 GitHub"), { target: { value: "服务器" } });
    await fireEvent.click(screen.getByRole("button", { name: "保存" }));
    await waitFor(() => expect(mocks.createEntry).toHaveBeenCalled());
    await waitFor(() => expect(mocks.updateEntry).not.toHaveBeenCalled());
  });

  it("编辑条目保存不带新解析时，key 元数据原样回传（后端按保留语义合并）", async () => {
    mocks.updateEntry.mockResolvedValue(undefined);
    mountForm({ editing: editingWithKey({ format: "ssh", algo: "ssh-ed25519", fingerprint: "SHA256:AbCdEfGh12345678", public_key: "ssh-ed25519 AAAA", comment: "cipher-test" }) });

    await waitFor(() => expect(screen.getByText(/已关联密钥/)).toBeTruthy());
    await fireEvent.click(screen.getByRole("button", { name: "保存" }));
    await waitFor(() => expect(mocks.updateEntry).toHaveBeenCalledTimes(1));
    const saved = mocks.updateEntry.mock.calls[0][0] as Entry;
    expect(saved.key).toMatchObject({ algo: "ssh-ed25519" });
    expect((saved.key as KeySecretView & { private_blob?: string }).private_blob).toBeUndefined();
  });

  it("移除密钥走确认弹层与门控命令，表单保持打开（审查 I2）", async () => {
    mocks.updateEntry.mockResolvedValue(undefined);
    const onsaved = vi.fn();
    mountForm({ editing: editingWithKey({ format: "ssh", algo: "ssh-rsa", fingerprint: "SHA256:ZZZZ9999", public_key: "ssh-rsa AAAA", comment: "" }), onsaved });

    await fireEvent.click(screen.getByRole("button", { name: "移除密钥" }));
    // 确认弹层出现
    expect(screen.getByText(/移除后需重新导入/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "确认移除" }));

    await waitFor(() => expect(mocks.keyRemove).toHaveBeenCalledWith("entry-1", null));
    // 表单保持打开：onsaved 不触发（不整层关闭、不丢弃未保存修改），
    // 仅密钥相关 UI 即时消失（可重新导入）
    expect(onsaved).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "保存" })).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("button", { name: "移除密钥" })).toBeNull());
    expect(screen.queryByText(/已关联密钥/)).toBeNull();
    // 绝不借道 update_entry 移除（key 通道无移除语义）
    expect(mocks.updateEntry).not.toHaveBeenCalled();
  });
});

describe("新建态模板选择卡（条目模板库 Task 2）", () => {
  const TEMPLATE_LABELS = ["登录", "安全笔记", "银行卡", "身份", "服务器", "数据库", "WiFi"];

  /** 取某骨架字段所在行的值输入框（label 输入框之外的另一个） */
  function valueInputOf(label: string): HTMLInputElement {
    const row = screen.getByDisplayValue(label).closest(".cf-row") as HTMLElement;
    return row.querySelector<HTMLInputElement>("input:not(.cf-label-input)")!;
  }

  it("new entry form shows template cards and applies card template", async () => {
    const onsaved = vi.fn();
    mocks.createEntry.mockResolvedValue({ id: "new-1" });
    mountForm({ onsaved });

    // 七张模板卡全部渲染（登录默认选中）
    for (const label of TEMPLATE_LABELS) {
      expect(screen.getByRole("button", { name: label })).toBeTruthy();
    }
    expect(screen.getByRole("button", { name: "登录" }).classList.contains("active")).toBe(true);

    // 点「银行卡」→ 卡号/持卡人/有效期/安全码/发卡行骨架出现，安全码为掩码输入（在役名，非 CVV）
    await fireEvent.click(screen.getByRole("button", { name: "银行卡" }));
    for (const label of ["卡号", "持卡人", "有效期", "安全码", "发卡行"]) {
      expect(screen.getByDisplayValue(label)).toBeTruthy();
    }
    const cvvRow = screen.getByDisplayValue("安全码").closest(".cf-row") as HTMLElement;
    expect(cvvRow.querySelector('input[type="password"]')).toBeTruthy();
    expect(valueInputOf("卡号").type).toBe("text");

    // 保存 → entry_type=card 落库
    await fireEvent.input(screen.getByPlaceholderText("如 GitHub"), { target: { value: "工资卡" } });
    await fireEvent.click(screen.getByRole("button", { name: "保存" }));
    await waitFor(() => expect(mocks.createEntry).toHaveBeenCalledTimes(1));
    expect((mocks.createEntry.mock.calls[0][0] as Entry).entry_type).toBe("card");
    expect(onsaved).toHaveBeenCalled();
  });

  it("switching template keeps already typed content", async () => {
    mocks.createEntry.mockResolvedValue({ id: "new-1" });
    mountForm();

    const titleInput = screen.getByPlaceholderText("如 GitHub") as HTMLInputElement;
    await fireEvent.input(titleInput, { target: { value: "我的条目" } });

    // 先选银行卡并填卡号，再切 WiFi
    await fireEvent.click(screen.getByRole("button", { name: "银行卡" }));
    await fireEvent.input(valueInputOf("卡号"), { target: { value: "6222020212345678" } });
    await fireEvent.click(screen.getByRole("button", { name: "WiFi" }));

    // 已输入的标题不被覆盖（applyTemplate 契约：不产 title/username/notes）
    expect(titleInput.value).toBe("我的条目");
    // 已填的自定义字段值保留，新模板骨架（加密方式）追加出现
    expect(screen.getByDisplayValue("6222020212345678")).toBeTruthy();
    expect(screen.getByDisplayValue("加密方式")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "保存" }));
    await waitFor(() => expect(mocks.createEntry).toHaveBeenCalledTimes(1));
    const payload = mocks.createEntry.mock.calls[0][0] as Entry;
    expect(payload.entry_type).toBe("wifi");
    expect(payload.title).toBe("我的条目");
  });

  it("编辑既有条目不出现模板选择卡（类型只读）", async () => {
    mocks.updateEntry.mockResolvedValue(undefined);
    mountForm({ editing: editingWithKey({ format: "ssh", algo: "ssh-ed25519", fingerprint: "SHA256:AbCdEfGh12345678", public_key: "ssh-ed25519 AAAA", comment: "" }) });

    await waitFor(() => expect(screen.getByText(/已关联密钥/)).toBeTruthy());
    for (const label of TEMPLATE_LABELS) {
      expect(screen.queryByRole("button", { name: label })).toBeNull();
    }
    // 类型仍以只读标签呈现
    expect(screen.getByText("登录")).toBeTruthy();
  });
});

describe("EntryForm 弹窗滚动与页脚结构（Vault Steel 二轮）", () => {
  it("字段位于 .modal-scroll-body 内，页脚与错误提示在滚动区外不重叠字段", () => {
    const { container } = mountForm();
    const modal = container.querySelector(".modal.entry-form-modal")!;
    expect(modal).not.toBeNull();
    const scroll = modal.querySelector(".modal-scroll-body")!;
    expect(scroll).not.toBeNull();
    expect(scroll.contains(screen.getByPlaceholderText("如 GitHub"))).toBe(true);
    const foot = modal.querySelector(".form-foot")!;
    expect(foot.parentElement).toBe(modal);
    expect(scroll.contains(foot)).toBe(false);
  });
});
