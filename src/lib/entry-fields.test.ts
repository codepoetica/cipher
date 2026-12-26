import { describe, expect, it } from "vitest";
import type { CustomField, Entry } from "./types";
import {
  cardNumberMask,
  entryTypeMeta,
  isLogin,
  primaryField,
  templateFields,
  typeLabel,
} from "./entry-fields";

function mk(partial: Partial<Entry>): Entry {
  return {
    id: "1",
    title: "",
    username: "",
    password: "",
    url: "",
    notes: "",
    categories: [],
    created_at: 0,
    updated_at: 0,
    totp_secret: null,
    custom_fields: [],
    password_changed_at: 0,
    password_history: [],
    last_used_at: 0,
    favorite: false,
    deleted_at: null,
    ...partial,
  };
}

describe("isLogin", () => {
  it("缺省/空串/login 视为登录", () => {
    expect(isLogin({})).toBe(true);
    expect(isLogin({ entry_type: "" })).toBe(true);
    expect(isLogin({ entry_type: "login" })).toBe(true);
  });
  it("其他类型非登录", () => {
    expect(isLogin({ entry_type: "card" })).toBe(false);
    expect(isLogin({ entry_type: "note" })).toBe(false);
    expect(isLogin({ entry_type: "identity" })).toBe(false);
  });
  it("未知类型按登录降级（前向兼容）", () => {
    expect(isLogin({ entry_type: "mystery" })).toBe(true);
  });
});

describe("templateFields（T2 起转发 entry-templates，单一事实源）", () => {
  it("登录/空类型无模板", () => {
    expect(templateFields("")).toEqual([]);
    expect(templateFields("login")).toEqual([]);
  });
  it("未知类型返回空数组（登录降级，前向兼容）", () => {
    expect(templateFields("mystery")).toEqual([]);
  });
  it("卡片骨架与模板卡同源：持卡人并入，安全码为 password", () => {
    const f = templateFields("card");
    expect(f.map((x) => x.label)).toEqual(["卡号", "持卡人", "有效期", "安全码", "发卡行"]);
    expect(f.find((x) => x.label === "安全码")?.field_type).toBe("password");
    expect(f.every((x) => x.value === "")).toBe(true);
  });
  it("身份骨架与模板卡同源：姓名居首、证件号码为 password、在役字段并入", () => {
    const f = templateFields("identity");
    expect(f.map((x) => x.label)).toEqual(["姓名", "证件号码", "手机号码", "邮箱", "地址", "签发机关", "有效期"]);
    expect(f.find((x) => x.label === "证件号码")?.field_type).toBe("password");
  });
  it("note 空；新增类型有骨架（server）", () => {
    expect(templateFields("note")).toEqual([]);
    expect(templateFields("server").map((x) => x.label)).toEqual(["主机", "端口"]);
  });
});

describe("primaryField", () => {
  const card = mk({
    entry_type: "card",
    custom_fields: [
      { label: "卡号", value: "6222020212345678", field_type: "text" },
      { label: "安全码", value: "123", field_type: "password" },
    ],
  });
  it("登录条目无主字段", () => {
    expect(primaryField(mk({}), "卡号")).toBeUndefined();
  });
  it("优先按 label 匹配 text 字段，跳过 password", () => {
    expect(primaryField(card, "卡号")?.value).toBe("6222020212345678");
  });
  it("label 不匹配时回退第一个 text 字段", () => {
    expect(primaryField(card, "不存在的标签")?.value).toBe("6222020212345678");
  });
  it("全部 password 时返回 undefined（避免把安全码当主字段复制）", () => {
    const onlyPw = mk({ entry_type: "identity", custom_fields: [{ label: "证件号码", value: "110101", field_type: "password" }] });
    expect(primaryField(onlyPw, "姓名")).toBeUndefined();
  });
});

describe("cardNumberMask", () => {
  it("16 位卡号掩码后 4 位、按 4 分组", () => {
    const e = mk({ entry_type: "card", custom_fields: [{ label: "卡号", value: "6222020212345678", field_type: "text" }] });
    expect(cardNumberMask(e)).toBe("•••• •••• •••• 5678");
  });
  it("无卡号字段返回 null", () => {
    expect(cardNumberMask(mk({ entry_type: "card", custom_fields: [] }))).toBeNull();
  });
  it("带分隔符的卡号同样可掩码", () => {
    const e = mk({ entry_type: "card", custom_fields: [{ label: "卡号", value: "6222-0202-1234-5678", field_type: "text" }] });
    expect(cardNumberMask(e)).toBe("•••• •••• •••• 5678");
  });
  it("15 位（Amex）卡号掩码长度补齐至 16 位、4 组干净分组", () => {
    const e = mk({ entry_type: "card", custom_fields: [{ label: "卡号", value: "378282246310005", field_type: "text" }] });
    expect(cardNumberMask(e)).toBe("•••• •••• •••• 0005");
  });
  it("13 位卡号掩码长度补齐至 16 位、4 组干净分组", () => {
    const e = mk({ entry_type: "card", custom_fields: [{ label: "卡号", value: "4000000000000", field_type: "text" }] });
    expect(cardNumberMask(e)).toBe("•••• •••• •••• 0000");
  });
});

describe("entryTypeMeta", () => {
  it("登录返回 null（走既有渲染）", () => {
    expect(entryTypeMeta(mk({}))).toBeNull();
  });
  it("笔记：图标+备注截断+复制备注", () => {
    const m = entryTypeMeta(mk({ entry_type: "note", notes: "这是一段很长的笔记内容，超过四十个字符的时候应该截断显示省略号！" }));
    expect(m?.icon).toBe("file-text");
    expect(m?.copyLabel).toBe("复制备注");
    expect(m?.copyValue.length).toBeGreaterThan(0);
  });
  it("卡片：复制卡号取真实值", () => {
    const m = entryTypeMeta(mk({ entry_type: "card", custom_fields: [{ label: "卡号", value: "6222020212345678", field_type: "text" }] }));
    expect(m?.icon).toBe("credit-card");
    expect(m?.copyLabel).toBe("复制卡号");
    expect(m?.copyValue).toBe("6222020212345678");
  });
  it("身份：显示姓名，复制姓名", () => {
    const m = entryTypeMeta(mk({ entry_type: "identity", custom_fields: [{ label: "姓名", value: "张三", field_type: "text" }] }));
    expect(m?.icon).toBe("user");
    expect(m?.primary).toBe("张三");
    expect(m?.copyValue).toBe("张三");
  });
  it("未知类型回退登录（防御）", () => {
    expect(entryTypeMeta(mk({ entry_type: "mystery" as any }))).toBeNull();
  });
});

describe("typeLabel", () => {
  it("已知类型映射", () => {
    expect(typeLabel("card")).toBe("银行卡");
    expect(typeLabel("identity")).toBe("身份");
    expect(typeLabel("note")).toBe("安全笔记");
    // T2 新增类型显示名（从模板 label 派生，用户可见名单一事实源）
    expect(typeLabel("server")).toBe("服务器");
    expect(typeLabel("database")).toBe("数据库");
    expect(typeLabel("wifi")).toBe("WiFi");
  });
  it("未知/缺省回退登录", () => {
    expect(typeLabel("")).toBe("登录");
    expect(typeLabel(undefined)).toBe("登录");
    expect(typeLabel("mystery")).toBe("登录");
  });
});
