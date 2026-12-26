/** TOTP 相关纯函数：otpauth:// 解析、base32 校验。独立成模块便于单元测试。 */

export const BASE32_RE = /^[A-Z2-7]+={0,2}$/;

export function normalizeTotp(input: string): string {
  let s = input.trim();
  if (s.startsWith("otpauth://")) {
    try {
      s = new URL(s).searchParams.get("secret") ?? "";
    } catch {
      s = "";
    }
  }
  return s.replace(/\s+/g, "").toUpperCase();
}

export function totpValidity(input: string): "empty" | "valid" | "invalid" {
  const s = input.trim().replace(/\s+/g, "").toUpperCase();
  if (!s) return "empty";
  if (!BASE32_RE.test(s) || s.replace(/=+$/, "").length < 8) return "invalid";
  return "valid";
}

/** 生成随机 TOTP 密钥（CSPRNG，默认 20 字节 = 160 bits = 32 个 base32 字符，RFC 4226 推荐）。 */
export function generateTotpSecret(byteLen = 20): string {
  const bytes = new Uint8Array(byteLen);
  crypto.getRandomValues(bytes);
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  let bits = 0;
  let nbits = 0;
  let out = "";
  for (let i = 0; i < bytes.length; i++) {
    bits = (bits << 8) | bytes[i];
    nbits += 8;
    while (nbits >= 5) {
      nbits -= 5;
      out += alphabet[(bits >> nbits) & 31];
    }
  }
  if (nbits > 0) out += alphabet[(bits << (5 - nbits)) & 31];
  return out;
}

/** 解析 otpauth://totp/Issuer:account?secret=…&issuer=…，返回 secret + 可选 issuer/account 与算法参数 */
export function parseOtpauth(input: string): { secret: string; issuer: string; account: string; algorithm: string; digits: number; period: number } | null {
  const s = input.trim();
  if (!s.startsWith("otpauth://")) return null;
  try {
    const url = new URL(s);
    const secret = (url.searchParams.get("secret") ?? "").replace(/\s+/g, "").toUpperCase();
    if (!secret) return null;
    // 非标准 scheme 下 URL 解析器把 "totp" 当作 host、label 在 pathname，
    // 因此 host+pathname 拼接才是完整 label（如 "totp/GitHub:alice@example.com"）
    const label = decodeURIComponent((url.host + url.pathname).replace(/^[a-z]+\/?/i, ""));
    let issuer = url.searchParams.get("issuer") ?? "";
    let account = url.searchParams.get("account") ?? "";
    if (!issuer || !account) {
      const idx = label.indexOf(":");
      if (idx >= 0) {
        issuer = issuer || label.slice(0, idx);
        account = account || label.slice(idx + 1);
      } else {
        issuer = issuer || label;
      }
    }
    return {
      secret,
      issuer,
      account,
      algorithm: (url.searchParams.get("algorithm") ?? "SHA1").toUpperCase(),
      digits: parseInt(url.searchParams.get("digits") ?? "6", 10) || 6,
      period: parseInt(url.searchParams.get("period") ?? "30", 10) || 30,
    };
  } catch {
    return null;
  }
}

/** 生成 otpauth:// URI（TOTP 扫码迁移用）。label = issuer:account，secret 为大写 base32。 */
export function buildOtpauthUri(
  secret: string,
  issuer: string,
  account: string,
  algorithm?: string | null,
  digits?: number | null,
  period?: number | null,
): string {
  const label = [issuer, account].filter(Boolean).join(":");
  const params = new URLSearchParams({ secret: secret.replace(/\s+/g, "").toUpperCase() });
  if (issuer) params.set("issuer", issuer);
  if (algorithm && algorithm !== "SHA1") params.set("algorithm", algorithm.toUpperCase());
  if (digits && digits !== 6) params.set("digits", String(digits));
  if (period && period !== 30) params.set("period", String(period));
  return `otpauth://totp/${encodeURIComponent(label)}?${params.toString()}`;
}
