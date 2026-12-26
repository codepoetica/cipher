import { describe, expect, it } from "vitest";
import { getMaxByteCapacity, getMinVersion } from "@raptorqr/core/qr/qr_encode";

describe("StaticQR 版本选择（回归：V5 normalize 陷阱）", () => {
  it("恢复码文本（8 个码 ~160B）选出版本容量足够", () => {
    const text = Array.from({ length: 8 }, (_, i) => `RECOVERY-${i}-ABCD2345`).join("\n");
    const bytes = new TextEncoder().encode(text);
    expect(bytes.length).toBeGreaterThan(100); // 确保是真实恢复码规模
    const v = Math.max(getMinVersion(bytes.length, "L"), 5);
    expect(bytes.length).toBeLessThanOrEqual(getMaxByteCapacity(v, "L"));
    // 关键回归：V5 容量装不下恢复码文本（旧逻辑被 normalize 骗选 V5）
    expect(bytes.length).toBeGreaterThan(getMaxByteCapacity(5, "L"));
    expect(v).toBeGreaterThan(5);
  });

  it("otpauth URI（~120B）选出版本容量足够", () => {
    const uri = "otpauth://totp/GitHub:alice%40example.com?secret=JBSWY3DPEHPK3PXPE7Q2YVNMJBSWY3DPEHPK3PXP&issuer=GitHub";
    const bytes = new TextEncoder().encode(uri);
    const v = Math.max(getMinVersion(bytes.length, "L"), 5);
    expect(bytes.length).toBeLessThanOrEqual(getMaxByteCapacity(v, "L"));
  });

  it("V30 容量上限防护", () => {
    const max = getMaxByteCapacity(30, "L");
    expect(getMinVersion(max, "L")).toBe(30);
    expect(max).toBeGreaterThan(1500); // 约 2KB 上限
  });
});
