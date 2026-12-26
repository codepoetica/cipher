import { describe, it, expect } from "vitest";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const css = readFileSync(new URL("../app.css", import.meta.url), "utf8");

describe("theme premium 不变量 — 无渐变/光晕令牌", () => {
  it("app.css 不含 --title-grad", () => expect(css).not.toContain("--title-grad"));
  it("app.css 不含 --brand-grad", () => expect(css).not.toContain("--brand-grad"));
  it("app.css 不含 --glow-accent", () => expect(css).not.toContain("--glow-accent"));
});

/** 收集 src 下全部生产源码（排除 *.test.ts，避免断言自身的字符串自证）。 */
function collectSources(): string {
  const libDir = fileURLToPath(new URL(".", import.meta.url));
  const appDir = fileURLToPath(new URL("..", import.meta.url));
  const files: string[] = [];
  const walk = (dir: string) => {
    for (const name of readdirSync(dir, { withFileTypes: true })) {
      const p = join(dir, name.name);
      if (name.isDirectory()) walk(p);
      else if (/\.(ts|svelte)$/.test(name.name) && !name.name.endsWith(".test.ts")) files.push(p);
    }
  };
  walk(libDir);
  walk(appDir);
  return files.map((f) => readFileSync(f, "utf8")).join("\n");
}

describe("theme premium 不变量 — 玻璃控制层已移除", () => {
  const src = collectSources();
  it("源码不含 applyGlass", () => expect(src).not.toContain("applyGlass"));
  it("源码不含 glass_level", () => expect(src).not.toContain("glass_level"));
  it("源码不含 data-glass", () => expect(src).not.toContain("data-glass"));
});
