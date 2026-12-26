import { describe, expect, it } from "vitest";
import { applyTemplate, ENTRY_TEMPLATES } from "./entry-templates";

describe("entry templates", () => {
  it("defines seven templates with login first", () => {
    // 七模板,login 居首;类型集合与顺序钉死
    expect(ENTRY_TEMPLATES.map((t) => t.type)).toEqual([
      "login",
      "note",
      "card",
      "identity",
      "server",
      "database",
      "wifi",
    ]);
    expect(ENTRY_TEMPLATES).toHaveLength(7);
    // 每个模板都有中文名与推荐图标(Icon 组件名)
    for (const tpl of ENTRY_TEMPLATES) {
      expect(tpl.label.length).toBeGreaterThan(0);
      expect(tpl.icon.length).toBeGreaterThan(0);
    }
  });

  it("card template presets hidden cvv field", () => {
    const card = ENTRY_TEMPLATES.find((t) => t.type === "card");
    expect(card).toBeTruthy();
    const preset = applyTemplate(card!);
    expect(preset.entryType).toBe("card");
    // 卡号/持卡人/有效期/发卡行可见,安全码为隐藏字段(修复轮裁定:在役骨架字段并入,持卡人回归;
    // 用户可见名照在役 UI 用「安全码」,不再叫 CVV)
    expect(preset.fields.map((f) => f.label)).toEqual(["卡号", "持卡人", "有效期", "安全码", "发卡行"]);
    for (const f of preset.fields) {
      // 字段值留空由用户填,模板只定义骨架
      expect(f.value).toBe("");
      // hidden 语义沿用 CustomField 既有 field_type:"password"
      expect(f.field_type === "password").toBe(f.label === "安全码");
    }
  });

  it("identity template: label 身份, 姓名 first, 证件号码 masked", () => {
    const identity = ENTRY_TEMPLATES.find((t) => t.type === "identity");
    // 显示名照在役 ENTRY_TYPE_LABELS(「身份」,非「身份信息」)
    expect(identity?.label).toBe("身份");
    const preset = applyTemplate(identity!);
    // 姓名居首:entryTypeMeta 按「姓名」取身份条目主字段,缺失会回退 title(T1 审查 Important 2);
    // 手机号码/邮箱/地址为在役骨架字段(修复轮裁定并入),签发机关/有效期为新模块追加
    expect(preset.fields.map((f) => f.label)).toEqual([
      "姓名",
      "证件号码",
      "手机号码",
      "邮箱",
      "地址",
      "签发机关",
      "有效期",
    ]);
    expect(preset.fields[0].field_type).toBe("text");
    // 证件号码为 password 型,掩码语义对齐在役模板(T1 审查 Important 1)
    expect(preset.fields.find((f) => f.label === "证件号码")?.field_type).toBe("password");
    expect(preset.fields.find((f) => f.label === "签发机关")?.field_type).toBe("text");
  });

  it("wifi template maps ssid to username and password", () => {
    const wifi = ENTRY_TEMPLATES.find((t) => t.type === "wifi");
    expect(wifi).toBeTruthy();
    // T2:Icon.svelte 补真 wifi 字形,不再借用雪花(审查 Minor 1)
    expect(wifi!.icon).toBe("wifi");
    const preset = applyTemplate(wifi!);
    expect(preset.entryType).toBe("wifi");
    // 骨架含 加密方式 自定义字段
    expect(preset.fields.map((f) => f.label)).toContain("加密方式");
    // notesHint 提示 SSID→用户名、密码→密码 的映射
    expect(preset.notesHint).toContain("SSID");
    expect(preset.notesHint).toContain("用户名");
    expect(preset.notesHint).toContain("密码");
  });

  it("applyTemplate preserves existing title and username", () => {
    const tpl = ENTRY_TEMPLATES[0];
    // 契约:applyTemplate 只产 entryType/字段骨架/notesHint,不产也不覆盖 title/username/notes
    const preset = applyTemplate(tpl, { title: "已填标题", username: "已填用户名", notes: "已填备注" });
    expect(preset).not.toHaveProperty("title");
    expect(preset).not.toHaveProperty("username");
    expect(preset).not.toHaveProperty("notes");
    expect(preset.entryType).toBe(tpl.type);
  });
});
