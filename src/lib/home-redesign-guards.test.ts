/**
 * 首页重设计评审修复钉子（整分支评审 I1/I3/M6 + 规格缺口 §6.2 输入分层）。
 * 沿用 glass-tokens.test.ts 的文本断言风格：不解析渲染，按 app.css 锚点守卫关键规则。
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const CSS = readFileSync(resolve(process.cwd(), "src/app.css"), "utf-8");

describe("首页重设计守护", () => {
  it("I1 桌面标题栏在解锁场景之上（z-index 2，窗口控制钮不被场景盖住）", () => {
    expect(CSS).toMatch(/main\.app-shell\.desktop > \.titlebar\s*\{[^}]*z-index:\s*2/);
  });

  it("I3 结果计数 mono（head-left .count），侧栏徽标无死 font-family", () => {
    const count = CSS.match(/\.head-left \.count\s*\{[^}]*\}/)![0];
    expect(count).toMatch(/font-family:\s*var\(--font-mono\)/);
    const navCount = CSS.match(/\.nav-count\s*\{[^}]*\}/)![0];
    expect((navCount.match(/font-family:/g) ?? []).length).toBe(1);
  });

  it("M6 印章辉光中心对准印章（scene-glow top ≤ 8%）", () => {
    const glow = CSS.match(/\.scene-glow\s*\{[^}]*\}/)![0];
    const top = Number(glow.match(/top:\s*([\d.]+)%/)![1]);
    expect(top).toBeLessThanOrEqual(8);
  });

  it("§6.2 解锁输入玻璃分层高光（inset 高光）", () => {
    expect(CSS).toMatch(/\.unlock-card input\s*\{[^}]*box-shadow:\s*inset 0 1px 0/);
  });
});
