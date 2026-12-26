import { describe, expect, it } from "vitest";
import { estimateStrength } from "./password-strength";

describe("estimateStrength", () => {
  it("空密码 score 0", () => {
    expect(estimateStrength("").score).toBe(0);
  });

  it("常见弱密码直接判极弱", () => {
    expect(estimateStrength("123456").score).toBe(0);
    expect(estimateStrength("Password1").label).toBe("极弱");
  });

  it("纯数字短密码弱", () => {
    const s = estimateStrength("1234567890");
    expect(s.score).toBeLessThanOrEqual(1);
  });

  it("短混合密码一般", () => {
    expect(estimateStrength("Abc123!").score).toBeGreaterThanOrEqual(2);
  });

  it("长混合+符号密码强", () => {
    const s = estimateStrength("Tr0ub4dor&3!xK9#pQ");
    expect(s.score).toBeGreaterThanOrEqual(3);
    expect(s.crackTime).toMatch(/年|千年/);
  });

  it("20 位随机串极强", () => {
    expect(estimateStrength("kF#9mQ2$vL7xN4!pZ8wR").score).toBe(4);
  });

  it("连续重复惩罚", () => {
    expect(estimateStrength("aaaaaaaaaaA1!").score).toBeLessThan(estimateStrength("kF#9mQ2$vL7xN4!pZ8wR").score);
  });
});
