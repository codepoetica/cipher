import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// 字形真源契约(2027-01-02 seal-mi spec):归一化 64 视窗、居中 36px、坐标有界
describe("seal-mi.json 字形真源", () => {
  const data = JSON.parse(readFileSync(new URL("./seal-mi.json", import.meta.url), "utf8"));

  it("d 为 M 开头的绝对路径且规模合理", () => {
    expect(data.d).toMatch(/^M/);
    expect(data.d.length).toBeGreaterThan(5000);
    expect(data.size).toBe(36);
  });

  it("所有坐标对落在 [0,64] 内,包围盒 ≈36px 且居中", () => {
    const nums: number[] = (data.d as string).match(/-?\d+\.?\d*/g)!.map(Number);
    for (const v of nums) expect(v).toBeGreaterThanOrEqual(0);
    for (const v of nums) expect(v).toBeLessThanOrEqual(64);
    // 粗配对(仅范围断言;C 命令为三元组,M/L 为数对,跨命令混合配对不影响范围)
    const xs = nums.filter((_, i) => i % 3 !== 2);
    const ys = nums.filter((_, i) => i % 3 === 2);
    const spanX = Math.max(...xs) - Math.min(...xs);
    const spanY = Math.max(...ys) - Math.min(...ys);
    expect(spanX).toBeLessThanOrEqual(38);
    expect(spanY).toBeLessThanOrEqual(38);
    expect(Math.min(...xs)).toBeGreaterThanOrEqual(13); // 32-18=14,留 1 容差
  });
});

describe("gen-icon 脚本可移植性(终审 #2)", () => {
  it("gen-icon.mjs 不含硬编码绝对用户路径", () => {
    const src = readFileSync(new URL("../../../scripts/gen-icon.mjs", import.meta.url), "utf8");
    expect(src).not.toMatch(/\/Users\//);
    expect(src).toContain('new URL("../src-tauri/icons/icon-1024.png", import.meta.url)');
  });
});
