import { describe, it, expect } from "vitest";
import { detectPlatform } from "./platform";

describe("detectPlatform", () => {
  it("iPhone UA → iOS + 移动端", () => {
    const p = detectPlatform({ ua: "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15", width: 393, maxTouchPoints: 5 });
    expect(p.isIOS).toBe(true);
    expect(p.isMobile).toBe(true);
  });

  it("桌面 macOS UA + 宽屏 → 非移动端非 iOS", () => {
    const p = detectPlatform({ ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/120.0.0.0 Safari/537.36", width: 1200, maxTouchPoints: 0 });
    expect(p.isIOS).toBe(false);
    expect(p.isMobile).toBe(false);
  });

  it("窄屏（<768px）即使非 iOS UA 也判定为移动端", () => {
    const p = detectPlatform({ ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X) AppleWebKit/537.36", width: 600, maxTouchPoints: 0 });
    expect(p.isMobile).toBe(true);
    expect(p.isIOS).toBe(false);
  });

  it("触屏设备（maxTouchPoints > 0）+ 宽屏判定为移动端", () => {
    const p = detectPlatform({ ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X) AppleWebKit/537.36", width: 1200, maxTouchPoints: 5 });
    expect(p.isMobile).toBe(true);
  });

  it("iPad UA → iOS + 移动端", () => {
    const p = detectPlatform({ ua: "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15", width: 1024, maxTouchPoints: 0 });
    expect(p.isIOS).toBe(true);
    expect(p.isMobile).toBe(true);
  });

  it("桌面 macOS UA → isMac", () => {
    const p = detectPlatform({ ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/120.0.0.0 Safari/537.36", width: 1200, maxTouchPoints: 0 });
    expect(p.isMac).toBe(true);
    expect(p.isMobile).toBe(false);
    expect(p.isIOS).toBe(false);
    expect(p.isWindows).toBe(false);
  });

  it("Windows UA → 非 isMac、是 isWindows", () => {
    const p = detectPlatform({ ua: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/120.0.0.0 Safari/537.36", width: 1200, maxTouchPoints: 0 });
    expect(p.isMac).toBe(false);
    expect(p.isWindows).toBe(true);
  });

  it("iPhone UA（含 like Mac OS X）→ 非 isMac、是 iOS", () => {
    const p = detectPlatform({ ua: "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15", width: 393, maxTouchPoints: 5 });
    expect(p.isMac).toBe(false);
    expect(p.isIOS).toBe(true);
  });
});
