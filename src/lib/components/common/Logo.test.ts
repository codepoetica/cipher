// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { render } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Logo from "./Logo.svelte";

describe("Logo seal(2027-01-02 小篆「密」A 方案)", () => {
  it("渲染唯一字形 path,填充为渐变(禁纯白),viewBox 0 0 64 64", () => {
    const { container } = render(Logo, { size: 40, showWord: false });
    const svg = container.querySelector("svg")!;
    expect(svg.getAttribute("viewBox")).toBe("0 0 64 64");
    const paths = svg.querySelectorAll("path");
    expect(paths.length).toBe(1);
    expect(paths[0].getAttribute("fill")).toMatch(/^url\(#seal-grad/);
    expect(paths[0].getAttribute("d")!.length).toBeGreaterThan(5000);
    // 旧解构笔画/点阵清除:不再有 line 元素与左下三点 circle(fill-opacity=0.6)
    expect(svg.querySelectorAll("line").length).toBe(0);
    expect(svg.querySelectorAll('circle[fill-opacity="0.6"]').length).toBe(0);
    // 转盘环保留
    expect(svg.querySelectorAll("circle").length).toBe(2); // 大环 + 指针点
  });

  it("多实例渐变 id 唯一且 fill 引用各自的渐变", () => {
    const { container: c1 } = render(Logo, { size: 24, showWord: false });
    const { container: c2 } = render(Logo, { size: 48, showWord: false });
    const ids = [c1, c2].map(
      (c) => c.querySelector("linearGradient")!.getAttribute("id"),
    );
    expect(ids[0]).not.toBe(ids[1]);
    for (const c of [c1, c2]) {
      const id = c.querySelector("linearGradient")!.getAttribute("id");
      const path = c.querySelector('path[fill^="url(#"]');
      expect(path?.getAttribute("fill")).toBe(`url(#${id})`);
    }
  });
});
