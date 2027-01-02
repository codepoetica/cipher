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

  it("§6.2 解锁输入玻璃分层高光（全局输入基样式，遗留1 全局化）", () => {
    expect(CSS).toMatch(/input,\s*select,\s*textarea\s*\{[^}]*box-shadow:\s*inset 0 1px 0/);
  });

  it("旧颗粒噪声令牌与样式已移除，新字形场令牌深浅成对", () => {
    expect(CSS).not.toMatch(/--unlock-noise-opacity/);
    expect(CSS).not.toMatch(/\.unlock-noise/);
    // 两个字形场令牌各自深浅成对、且深值大于浅值
    for (const token of ["--unlock-glyph-opacity", "--glyphfield-opacity"]) {
      const pairs = CSS.match(new RegExp(`${token}:\\s*[\\d.]+\\s*;`, "g")) ?? [];
      expect(pairs.length).toBe(2); // 深浅各一处
      const [d, l] = pairs.map((s) => Number(s.match(/([\d.]+)\s*;/)![1]));
      expect(d).toBeGreaterThan(l);
    }
    // F1：解锁场景必须实际消费专用令牌（否则组件落在通用 0.07/0.05 上，门面比设计淡 40%）
    expect(CSS).toMatch(/\.unlock-scene\s*\{[^}]*--glyphfield-opacity:\s*var\(--unlock-glyph-opacity\)/);
  });

  it("GlyphField 仅出现在五个白名单消费点", async () => {
    const { readdirSync, readFileSync } = await import("node:fs");
    const { resolve } = await import("node:path");
    const walk = (dir: string): string[] =>
      readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
        e.isDirectory() ? walk(resolve(dir, e.name)) : [resolve(dir, e.name)],
      );
    const srcDir = resolve(process.cwd(), "src");
    const hits = walk(resolve(srcDir, "lib"))
      .concat(walk(resolve(srcDir, "routes")))
      .filter((f) => f.endsWith(".svelte"))
      .filter((f) => readFileSync(f, "utf-8").includes("GlyphField"))
      .filter((f) => !f.includes("common/GlyphField.svelte")); // 组件自身不计
    const rel = hits.map((f) => f.slice(srcDir.length + 1)).sort();
    expect(rel).toEqual([
      "lib/components/HelpAbout.svelte",
      "lib/components/MainContent.svelte",
      "lib/components/Unlock.svelte",
      "lib/components/health/HealthPanel.svelte",
      "lib/components/quickpanel/QuickPanel.svelte",
    ]);
  });

  it("三主弹层眉标就位（深化 D2）", () => {
    for (const [file, eyebrow] of [
      ["entry/EntryDetail.svelte", "ENTRY · 条目详情"],
      ["health/HealthPanel.svelte", "HEALTH · 健康报告"],
      ["settings/Settings.svelte", "SETTINGS · 设置"],
    ] as const) {
      const text = readFileSync(resolve(process.cwd(), "src/lib/components", file), "utf-8");
      expect(text).toContain("modal-eyebrow");
      expect(text).toContain(eyebrow);
    }
    // 评审 I1：眉标必须独占一行位于标题上方（modal-head 为 flex 行，需换行规则 + 眉标整行占位）
    expect(CSS).toMatch(/\.modal-head:has\(> \.modal-eyebrow\)\s*\{[^}]*flex-wrap:\s*wrap/);
    const eyebrowRule = CSS.match(/\.modal-eyebrow\s*\{[^}]*\}/)![0];
    expect(eyebrowRule).toMatch(/flex:\s*0\s+0\s+100%/);
  });
});
