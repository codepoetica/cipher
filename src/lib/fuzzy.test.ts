import { describe, it, expect } from "vitest";
import { levenshtein, fuzzyMatch } from "./fuzzy";

describe("levenshtein", () => {
  it("相同/空串边界", () => {
    expect(levenshtein("abc", "abc")).toBe(0);
    expect(levenshtein("", "")).toBe(0);
    expect(levenshtein("abc", "")).toBe(3);
  });
  it("替换/插入/删除各计 1", () => {
    expect(levenshtein("kitten", "sitting")).toBe(3);
    expect(levenshtein("abc", "abx")).toBe(1);
  });
});

describe("fuzzyMatch", () => {
  it("子串包含直接命中", () => {
    expect(fuzzyMatch("GitHub", "git")).toBe(true);
  });
  it("容忍一处拼写错误", () => {
    expect(fuzzyMatch("Github", "Githu")).toBe(true); // 少一个字符
    expect(fuzzyMatch("bankofchina", "bankofchna")).toBe(true); // 错位
  });
  it("误差过大不命中", () => {
    expect(fuzzyMatch("bankofchina", "citibank")).toBe(false);
  });
  it("查询过短不做模糊", () => {
    expect(fuzzyMatch("abcdef", "xy")).toBe(false);
  });
  it("大小写不敏感", () => {
    expect(fuzzyMatch("MAIL.BAIDU.COM", "baidu")).toBe(true);
  });
});
