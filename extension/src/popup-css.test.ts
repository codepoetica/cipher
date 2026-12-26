/** popup 迷你玻璃令牌守护(spec 2026-09-12 liquid-glass-v2 §6):base+alpha 合成公式 + 切片断言(开票②) */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, it, expect } from "vitest";

const CSS = readFileSync(resolve(process.cwd(), "extension/popup.css"), "utf-8");

const TOKENS = [
  "--glass-base-top",
  "--glass-base-bottom",
  "--glass-alpha",
  "--glass-blur",
  "--glass-frost",
  "--glass-edge-hi",
  "--glass-edge-lo",
  "--glass-ring",
  "--glass-shadow",
];

describe("popup 迷你玻璃令牌(spec 2026-09-12 liquid-glass-v2)", () => {
  it("亮暗两块 base/alpha 令牌齐全,合成公式只在亮色 :root 写一次", () => {
    const darkAt = CSS.indexOf(':root[data-theme="dark"]');
    expect(darkAt, "缺少暗色令牌块").toBeGreaterThan(-1);
    for (const t of TOKENS) {
      expect(CSS.slice(0, darkAt), `亮色块缺 ${t}`).toContain(t);
      expect(CSS.slice(darkAt), `暗色块缺 ${t}`).toContain(t);
    }
    expect((CSS.match(/--glass-bg:/g) ?? []).length, "--glass-bg 只能合成一次").toBe(1);
    expect(CSS).toContain(
      "color-mix(in srgb, var(--glass-base-top) calc(var(--glass-alpha) * 100%), transparent)",
    );
    expect(CSS).toContain("synced with src/app.css glass recipe");
    expect(CSS).toContain("spec 2026-09-12 liquid-glass-v2");
    expect(CSS.slice(0, darkAt)).toContain("--glass-alpha: 0.62");
    expect(CSS.slice(darkAt)).toContain("--glass-alpha: 0.55");
  });

  it("header 玻璃面板带 position:relative 与 specular ::after 层", () => {
    const at = CSS.indexOf(".header {");
    expect(at, "缺少 .header 规则").toBeGreaterThan(-1);
    const header = CSS.slice(at, CSS.indexOf("}", at));
    expect(header).not.toContain("background: #1a1a2e");
    expect(header).toContain("var(--glass-bg)");
    expect(header).toContain("position: relative");

    const sa = CSS.indexOf(".header::after");
    expect(sa, "缺少 specular ::after 层").toBeGreaterThan(-1);
    const after = CSS.slice(sa, CSS.indexOf("}", sa));
    expect(after).toContain("radial-gradient(170px circle at var(--spec-x, 50%) var(--spec-y, 32%)");
    expect(after).toContain("var(--spec-color), transparent 62%");
    expect(after).toContain("opacity: var(--spec-on, 0)");
    expect(after).toContain("pointer-events: none");
  });
});
