import { describe, expect, it } from "vitest";
import {
  needsSystemAppearance,
  resolveAppearance,
  selectAppearanceMode,
  toggleAppearanceLightDark,
} from "./appearance";
import type { Settings } from "./types";

const base: Settings = {
  theme: "system",
  auto_lock_minutes: 5,
  clipboard_clear_seconds: 30,
  categories: [],
  password_rotation_days: 90,
  compact_list: false,
  hello_confirm: false,
  mfa_enabled: false,
  privacy_blur: false,
  proxy_url: "",
  capture_protect: true,
  clipboard_protect: false,
  blur_lock_seconds: 30,
  appearance_mode: "system",
  window_vibrancy: false,
};

const s = (patch: Partial<Settings>): Settings => ({ ...base, ...patch });

describe("resolveAppearance — appearance_mode 单一真源（Vault Steel §11）", () => {
  it("显式 light/dark 优先于 theme", () => {
    expect(resolveAppearance(s({ appearance_mode: "light", theme: "dark" }), "dark").resolvedMode).toBe("light");
    expect(resolveAppearance(s({ appearance_mode: "dark", theme: "light" }), "light").resolvedMode).toBe("dark");
  });
  it("mode=system 时回落 theme 显式值", () => {
    expect(resolveAppearance(s({ theme: "light" }), "dark").resolvedMode).toBe("light");
    expect(resolveAppearance(s({ theme: "dark" }), "light").resolvedMode).toBe("dark");
  });
  it("mode=system 且 theme=system/缺省 → 跟随系统", () => {
    expect(resolveAppearance(s({}), "dark").resolvedMode).toBe("dark");
    expect(resolveAppearance(s({}), "light").resolvedMode).toBe("light");
    expect(resolveAppearance(s({ theme: "" }), "light").resolvedMode).toBe("light");
  });
  it("旧主题变体一律钳制为 dark（与 theme.resolveTheme 语义一致）", () => {
    for (const legacy of ["dark-green", "dark-amber", "warm", "gray"]) {
      expect(resolveAppearance(s({ theme: legacy }), "light").resolvedMode).toBe("dark");
    }
  });
});

describe("selectAppearanceMode", () => {
  it("只改 appearance_mode", () => {
    const next = selectAppearanceMode(base, "dark");
    expect(next.appearance_mode).toBe("dark");
    expect(next.theme).toBe(base.theme);
  });
});

describe("toggleAppearanceLightDark — 解析当前明暗后写显式对立面", () => {
  it("theme=system 跟随 dark → 切到 light", () => {
    expect(toggleAppearanceLightDark(base, "dark").appearance_mode).toBe("light");
  });
  it("mode=light → 写 dark；mode=dark → 写 light", () => {
    expect(toggleAppearanceLightDark(s({ appearance_mode: "light" }), "dark").appearance_mode).toBe("dark");
    expect(toggleAppearanceLightDark(s({ appearance_mode: "dark" }), "dark").appearance_mode).toBe("light");
  });
  it("旧变体 theme（恒 dark）→ 切到 light", () => {
    expect(toggleAppearanceLightDark(s({ theme: "warm" }), "light").appearance_mode).toBe("light");
  });
});

describe("needsSystemAppearance — 仅 system 且未显式锁定时跟随", () => {
  it("mode=system + theme=system/缺省 → true", () => {
    expect(needsSystemAppearance(base)).toBe(true);
    expect(needsSystemAppearance(s({ theme: "" }))).toBe(true);
  });
  it("mode 显式 → false", () => {
    expect(needsSystemAppearance(s({ appearance_mode: "dark" }))).toBe(false);
  });
  it("旧变体 theme 恒 dark，不随系统 → false", () => {
    expect(needsSystemAppearance(s({ theme: "warm" }))).toBe(false);
  });
});
