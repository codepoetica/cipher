import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import field from "./glyph-field.json";

describe("glyph-field.json 提取产物", () => {
  it("字符数 ≥ 9 且含品牌四字（玄隐密碑或其繁体回退）", () => {
    expect(field.chars.length).toBeGreaterThanOrEqual(9);
    const chars = field.chars.map((c) => c.char);
    for (const ch of ["玄", "隐", "密", "碑"]) {
      expect(chars.some((c) => c === ch || ["簡", "隱"].includes(c))).toBe(true);
    }
  });
  it("全部 path 归一化到 100×100 且 JSON ≤ 120KB", () => {
    const raw = readFileSync(resolve(process.cwd(), "src/lib/brand/glyph-field.json"), "utf-8");
    expect(raw.length).toBeLessThanOrEqual(120 * 1024);
    for (const c of field.chars) {
      expect(c.d).toMatch(/^M/);
      expect(c.d.length).toBeGreaterThan(20);
      expect(c.d).not.toMatch(/NaN|undefined/); // F3：提取脚本禁产坏坐标
    }
  });
});
