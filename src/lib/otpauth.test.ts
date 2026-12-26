import { describe, expect, it } from "vitest";
import { buildOtpauthUri, generateTotpSecret, normalizeTotp, parseOtpauth, totpValidity } from "./otpauth";

describe("normalizeTotp", () => {
  it("去空格并转大写", () => {
    expect(normalizeTotp(" jbsw y3dp ")).toBe("JBSWY3DP");
  });

  it("从 otpauth:// 提取 secret", () => {
    expect(normalizeTotp("otpauth://totp/GitHub:me?secret=jbswy3dpehpk3pxp&issuer=GitHub")).toBe(
      "JBSWY3DPEHPK3PXP",
    );
  });
});

describe("totpValidity", () => {
  it("空输入返回 empty", () => {
    expect(totpValidity("")).toBe("empty");
    expect(totpValidity("   ")).toBe("empty");
  });

  it("合法 base32 返回 valid", () => {
    expect(totpValidity("JBSWY3DPEHPK3PXP")).toBe("valid");
    expect(totpValidity("JBSWY3DPEHPK3PXPA")).toBe("valid");
  });

  it("非法字符或过短返回 invalid", () => {
    expect(totpValidity("JBSWY3D")) .toBe("invalid"); // 过短
    expect(totpValidity("JBSWY3DP1")).toBe("invalid"); // 1 不在 base32
    expect(totpValidity("JBSWY3DP-")).toBe("invalid");
  });
});

describe("parseOtpauth", () => {
  it("解析 secret + issuer + account", () => {
    const r = parseOtpauth("otpauth://totp/GitHub:alice%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=GitHub");
    expect(r).toEqual({ secret: "JBSWY3DPEHPK3PXP", issuer: "GitHub", account: "alice@example.com", algorithm: "SHA1", digits: 6, period: 30 });
  });

  it("label 中无冒号时整个作为 issuer", () => {
    const r = parseOtpauth("otpauth://totp/MySite?secret=JBSWY3DPEHPK3PXP");
    expect(r).toEqual({ secret: "JBSWY3DPEHPK3PXP", issuer: "MySite", account: "", algorithm: "SHA1", digits: 6, period: 30 });
  });

  it("非 otpauth 或缺 secret 返回 null", () => {
    expect(parseOtpauth("https://example.com")).toBeNull();
    expect(parseOtpauth("otpauth://totp/X?issuer=X")).toBeNull();
  });

  it("secret 去空格转大写", () => {
    const r = parseOtpauth("otpauth://totp/X?secret=jbsw y3dp");
    expect(r?.secret).toBe("JBSWY3DP");
  });
});

describe("buildOtpauthUri", () => {
  it("生成标准 otpauth URI 并可被 parseOtpauth 往返解析", () => {
    const uri = buildOtpauthUri("jbsw y3dp", "GitHub", "alice@example.com");
    expect(uri).toContain("otpauth://totp/");
    expect(uri).toContain("secret=JBSWY3DP");
    expect(uri).toContain("issuer=GitHub");
    const r = parseOtpauth(uri);
    expect(r).toEqual({
      secret: "JBSWY3DP",
      issuer: "GitHub",
      account: "alice@example.com",
      algorithm: "SHA1",
      digits: 6,
      period: 30,
    });
  });

  it("SHA256 / 位数 / 步长参数往返保留", () => {
    const uri = buildOtpauthUri("JBSWY3DPEHPK3PXP", "GitHub", "u", "SHA256", 8, 60);
    expect(uri).toContain("algorithm=SHA256");
    expect(uri).toContain("digits=8");
    expect(uri).toContain("period=60");
    const r = parseOtpauth(uri);
    expect(r?.algorithm).toBe("SHA256");
    expect(r?.digits).toBe(8);
    expect(r?.period).toBe(60);
  });

  it("无 issuer/account 时 label 为空也不报错", () => {
    const uri = buildOtpauthUri("JBSWY3DPEHPK3PXP", "", "");
    expect(uri.startsWith("otpauth://totp/?secret=")).toBe(true);
  });
});

describe("generateTotpSecret", () => {
  it("生成 32 位合法 base32 密钥（160 bits）", () => {
    const s = generateTotpSecret();
    expect(s).toMatch(/^[A-Z2-7]{32}$/);
    expect(totpValidity(s)).toBe("valid");
  });

  it("可自定义字节长度且每次不同（随机性）", () => {
    const a = generateTotpSecret();
    const b = generateTotpSecret();
    expect(a).not.toBe(b);
    expect(generateTotpSecret(16)).toMatch(/^[A-Z2-7]{26}$/); // 128 bits
  });
});
