import { describe, expect, it } from "vitest";
import { parseSearchQuery, removeSearchToken, searchTokens } from "./search-syntax";

describe("parseSearchQuery（V41 搜索语法）", () => {
  it("混合查询：文本发后端，语法记号留给客户端", () => {
    const r = parseSearchQuery("GitHub category:工作 weak favorite:true");
    expect(r.text).toBe("github");
    expect(r.category).toBe("工作");
    expect(r.favorite).toBe(true);
    expect([...r.health]).toEqual(["weak"]);
  });

  it("纯语法无文本：text 为空串（后端取全量供客户端过滤）", () => {
    const r = parseSearchQuery("category:银行 weak expired");
    expect(r.text).toBe("");
    expect(r.category).toBe("银行");
    expect([...r.health]).toEqual(["weak", "expired"]);
  });

  it("纯文本：无任何语法过滤", () => {
    const r = parseSearchQuery("GitHub");
    expect(r.text).toBe("github");
    expect(r.category).toBeNull();
    expect(r.favorite).toBeNull();
    expect(r.health.size).toBe(0);
  });

  it("favorite 支持真假与数字形式", () => {
    expect(parseSearchQuery("favorite:1").favorite).toBe(true);
    expect(parseSearchQuery("favorite:false").favorite).toBe(false);
    expect(parseSearchQuery("favorite:0").favorite).toBe(false);
  });

  it("空串与纯空白", () => {
    expect(parseSearchQuery("").text).toBe("");
    expect(parseSearchQuery("   ").text).toBe("");
    expect(parseSearchQuery("").category).toBeNull();
  });

  it("非语法前缀词不做误伤（如 weakish、category 本体）", () => {
    const r = parseSearchQuery("weakish categories");
    expect(r.text).toBe("weakish categories");
    expect(r.health.size).toBe(0);
    expect(r.category).toBeNull();
  });
});

describe("searchTokens（Task 4 记号视图）", () => {
  it("返回类型化可移除记号：category / favorite / health，顺序稳定", () => {
    expect(searchTokens("GitHub category:工作 weak favorite:true stale")).toEqual([
      { kind: "category", value: "工作" },
      { kind: "favorite", value: true },
      { kind: "health", value: "weak" },
      { kind: "health", value: "stale" },
    ]);
  });

  it("纯文本无记号；空查询为空数组", () => {
    expect(searchTokens("github")).toEqual([]);
    expect(searchTokens("")).toEqual([]);
  });

  it("重复健康词只产生一个记号", () => {
    expect(searchTokens("weak weak")).toEqual([{ kind: "health", value: "weak" }]);
  });
});

describe("removeSearchToken（Task 4 单记号移除）", () => {
  it("移除健康词记号，保留自由文本与其它记号（自由文本大小写不变）", () => {
    const next = removeSearchToken("GitHub category:工作 weak", { kind: "health", value: "weak" });
    expect(next).toBe("GitHub category:工作");
    const r = parseSearchQuery(next);
    expect(r.text).toBe("github");
    expect(r.category).toBe("工作");
    expect(r.health.size).toBe(0);
  });

  it("移除 category 记号，保留自由文本与健康词", () => {
    expect(removeSearchToken("GitHub weak category:工作", { kind: "category", value: "工作" })).toBe(
      "GitHub weak",
    );
  });

  it("移除 favorite 记号（兼容数字写法）", () => {
    expect(removeSearchToken("favorite:true github", { kind: "favorite", value: true })).toBe("github");
    expect(removeSearchToken("favorite:1 github", { kind: "favorite", value: true })).toBe("github");
  });

  it("查询中没有该记号时原样返回", () => {
    expect(removeSearchToken("github weakish", { kind: "health", value: "weak" })).toBe("github weakish");
  });
});
