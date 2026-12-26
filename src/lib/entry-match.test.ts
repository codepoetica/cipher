import { describe, expect, it } from "vitest";
import type { SafeEntry } from "./types";
import { matchEntry } from "./entry-match";

function entry(over: Partial<SafeEntry> = {}): SafeEntry {
  return {
    id: "e1", title: "", username: "", url: "", notes: "", entry_type: "login",
    created_at: 0, updated_at: 0, last_used_at: 0, password_changed_at: 0,
    deleted_at: null, favorite: false, categories: [], custom_fields: [],
    passkeys: [], password_history: [], has_totp: false,
    ...over,
  };
}

function match(e: SafeEntry, ...tokens: string[]) {
  return matchEntry(e, tokens, new Map());
}

describe("matchEntry（多词 AND + 拼音 + 模糊）", () => {
  it("多词 AND：两个词都要命中", () => {
    const e = entry({ title: "GitHub", categories: ["工作"] });
    expect(match(e, "github", "工作")).not.toBeNull();
    expect(match(e, "github", "不存在")).toBeNull();
    expect(match(e, "工作", "github")).not.toBeNull();
  });
  it("空 token 列表直接不命中", () => {
    expect(match(entry({ title: "GitHub" }))).toBeNull();
  });
  it("返回第一个 token 的命中，query 保持原样", () => {
    const e = entry({ title: "GitHub", username: "sun@x.com" });
    const hit = match(e, "GitHub", "sun");
    expect(hit).not.toBeNull();
    expect(hit!.field).toBe("title");
    expect(hit!.query).toBe("GitHub");
  });
  it("拼音全拼：gonghang → 工商银行", () => {
    const e = entry({ title: "工商银行" });
    const hit = match(e, "gonghang");
    expect(hit?.field).toBe("pinyin-title");
    expect(hit?.query).toBe("gonghang");
  });
  it("拼音首字母：gs → 工商银行", () => {
    expect(match(entry({ title: "工商银行" }), "gs")?.field).toBe("pinyin-title");
  });
  it("拼音跨音节部分：gongh → 工商银行（末段允许前缀）", () => {
    expect(match(entry({ title: "工商银行" }), "gongh")?.field).toBe("pinyin-title");
  });
  it("拼音不命中：ascii 但不对应", () => {
    expect(match(entry({ title: "工商银行" }), "xyz")).toBeNull();
  });
  it("中文标题不带拼音分支：直接子串命中", () => {
    expect(match(entry({ title: "工商银行" }), "银行")?.field).toBe("title");
  });
  it("模糊兜底：GitHub / Githu（少一字符）", () => {
    expect(match(entry({ title: "GitHub" }), "Githu")?.field).toBe("title");
  });
  it("V-49：password 类型自定义字段的值不可搜", () => {
    const e = entry({ custom_fields: [{ label: "验证码", value: "secret123", field_type: "password" }] });
    expect(match(e, "secret123")).toBeNull();
  });
  it("V-49：password 类型自定义字段的标签可搜", () => {
    const e = entry({ custom_fields: [{ label: "验证码", value: "secret123", field_type: "password" }] });
    expect(match(e, "验证码")?.field).toBe("custom");
  });
  it("text 类型自定义字段的值可搜", () => {
    const e = entry({ custom_fields: [{ label: "工号", value: "A-1024", field_type: "text" }] });
    expect(match(e, "1024")?.field).toBe("custom");
  });
  it("分类命中：category → 字段名 category", () => {
    expect(match(entry({ categories: ["银行"] }), "银行")?.field).toBe("category");
  });
  it("username / url / notes 子串命中", () => {
    expect(match(entry({ username: "sun@x.com" }), "sun")?.field).toBe("username");
    expect(match(entry({ url: "https://example.com" }), "example")?.field).toBe("url");
    expect(match(entry({ notes: "备用邮箱" }), "备用")?.field).toBe("notes");
  });
  it("密钥指纹片段可命中（spec 2026-08-28：搜索覆盖 algo/指纹/注释）", () => {
    const e = entry({
      key: { format: "ssh", algo: "ssh-ed25519", fingerprint: "SHA256:AbCdEf1234567890", public_key: "", comment: "sun@laptop" },
    });
    // 指纹片段（不含 SHA256: 前缀）也能命中
    expect(match(e, "abcdef12")?.field).toBe("key-fingerprint");
    expect(match(e, "laptop")?.field).toBe("key-comment");
    expect(match(e, "ed25519")?.field).toBe("key-algo");
    // 无密钥的条目不因指纹词误命中
    expect(match(entry({ title: "GitHub" }), "abcdef12")).toBeNull();
  });
});
