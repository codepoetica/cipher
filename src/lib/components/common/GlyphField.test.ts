// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { render } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import GlyphField from "./GlyphField.svelte";

describe("GlyphField", () => {
  it("aria-hidden 静态装饰，字符实例来自 glyph-field.json", () => {
    const { container } = render(GlyphField, { seed: 7 });
    const root = container.querySelector(".glyph-field")!;
    expect(root.getAttribute("aria-hidden")).toBe("true");
    expect(root.querySelectorAll("path").length).toBeGreaterThanOrEqual(8);
  });
  it("同 seed 布局逐字节一致；不同 seed 布局不同", () => {
    const a = render(GlyphField, { seed: 7 }).container.innerHTML;
    const a2 = render(GlyphField, { seed: 7 }).container.innerHTML;
    const b = render(GlyphField, { seed: 8 }).container.innerHTML;
    expect(a).toBe(a2);
    expect(a).not.toBe(b);
  });
  it("中心留白：实例不落中心矩形", () => {
    const { container } = render(GlyphField, { seed: 7, density: 1 });
    // viewBox 800×500；中心矩形 x∈[260,540] y∈[140,360] 内不得有实例原点
    for (const g of container.querySelectorAll("g.gf-char")) {
      const x = Number(g.getAttribute("data-x"));
      const y = Number(g.getAttribute("data-y"));
      expect(x < 260 || x > 540 || y < 140 || y > 360).toBe(true);
    }
  });
  it("density=0 时不渲染实例", () => {
    const { container } = render(GlyphField, { density: 0 });
    expect(container.querySelectorAll("path").length).toBe(0);
  });
});
