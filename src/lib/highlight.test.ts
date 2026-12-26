import { describe, it, expect } from "vitest";
import { highlightSegments } from "./highlight";

describe("highlightSegments", () => {
  it("空查询返回整段非高亮", () => {
    expect(highlightSegments("GitHub", "")).toEqual([{ mark: false, text: "GitHub" }]);
  });
  it("命中返回 前/高亮/后 三段", () => {
    expect(highlightSegments("my GitHub account", "github")).toEqual([
      { mark: false, text: "my " },
      { mark: true, text: "GitHub" },
      { mark: false, text: " account" },
    ]);
  });
  it("大小写不敏感", () => {
    expect(highlightSegments("github", "GITHUB")).toEqual([{ mark: true, text: "github" }]);
  });
  it("未命中返回整段非高亮", () => {
    expect(highlightSegments("GitHub", "zzz")).toEqual([{ mark: false, text: "GitHub" }]);
  });
  it("恶意 HTML 标签原样保留为纯文本（不生成 HTML）", () => {
    const segs = highlightSegments('<img src=x onerror="alert(1)">', "onerror");
    expect(segs).toEqual([
      { mark: false, text: '<img src=x ' },
      { mark: true, text: "onerror" },
      { mark: false, text: '="alert(1)">' },
    ]);
    expect(segs.map((s) => s.text).join("")).toBe('<img src=x onerror="alert(1)">');
  });
});
