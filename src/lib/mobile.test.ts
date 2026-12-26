import { describe, it, expect } from "vitest";
import { shouldApplyMobile } from "./mobile";

describe("shouldApplyMobile", () => {
  it("isMobile=true → 应挂载 mobile 类", () => {
    expect(shouldApplyMobile({ isMobile: true })).toBe(true);
  });

  it("isMobile=false → 不挂载(桌面端)", () => {
    expect(shouldApplyMobile({ isMobile: false })).toBe(false);
  });
});
