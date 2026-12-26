import { describe, expect, it } from "vitest";
import { resolveTheme, themeToggleState } from "./theme";

describe("resolveTheme — 旧主题变体钳制为 dark（Vault Steel §1.3）", () => {
  it("dark-green / dark-amber / warm / gray → dark", () => {
    expect(resolveTheme("dark-green")).toBe("dark");
    expect(resolveTheme("dark-amber")).toBe("dark");
    expect(resolveTheme("warm")).toBe("dark");
    expect(resolveTheme("gray")).toBe("dark");
  });
  it("light → light；dark → dark", () => {
    expect(resolveTheme("light")).toBe("light");
    expect(resolveTheme("dark")).toBe("dark");
  });
});

describe("themeToggleState — 主题快捷钮保留深色风味", () => {
  it("深色 → light，并记住深色款", () => {
    expect(themeToggleState("dark", "dark", "dark")).toEqual({ next: "light", lastDark: "dark" });
  });
  it("深绿 → light，记住 dark-green", () => {
    expect(themeToggleState("dark-green", "dark", "dark")).toEqual({ next: "light", lastDark: "dark-green" });
  });
  it("light → 回上次深色款", () => {
    expect(themeToggleState("light", "light", "dark-green")).toEqual({ next: "dark-green", lastDark: "dark-green" });
  });
  it("warm（深色态）→ light，记住 warm", () => {
    expect(themeToggleState("warm", "dark", "dark")).toEqual({ next: "light", lastDark: "warm" });
  });
  it("system 深色 → light，记住紫罗兰 dark", () => {
    expect(themeToggleState("system", "dark", "dark")).toEqual({ next: "light", lastDark: "dark" });
  });
});
