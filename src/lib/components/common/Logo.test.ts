// @vitest-environment jsdom
import "@testing-library/svelte/vitest";
import { render } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Logo from "./Logo.svelte";

describe("Logo seal(2027-01-02 小篆「密」A 方案)", () => {
  it("渲染唯一字形 path,填充为 seal-grad 渐变(禁纯白),viewBox 0 0 64 64", () => {
    const { container } = render(Logo, { size: 40, showWord: false });
    const svg = container.querySelector("svg")!;
    expect(svg.getAttribute("viewBox")).toBe("0 0 64 64");
    const paths = svg.querySelectorAll("path");
    expect(paths.length).toBe(1);
    expect(paths[0].getAttribute("fill")).toBe("url(#seal-grad)");
    expect(paths[0].getAttribute("d")!.length).toBeGreaterThan(5000);
    // 旧解构笔画/点阵清除:不再有 line 元素与左下三点 circle(fill-opacity=0.6)
    expect(svg.querySelectorAll("line").length).toBe(0);
    expect(svg.querySelectorAll('circle[fill-opacity="0.6"]').length).toBe(0);
    // 转盘环保留
    expect(svg.querySelectorAll("circle").length).toBe(2); // 大环 + 指针点
  });
});
