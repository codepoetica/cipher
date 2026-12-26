/** 密码强度估算（简化 zxcvbn：字符集熵 + 模式惩罚，离线零依赖）。 */

export interface Strength {
  score: 0 | 1 | 2 | 3 | 4;
  label: string;
  crackTime: string;
}

const LABELS = ["极弱", "弱", "一般", "强", "极强"] as const;

// 前端精简常见弱密码清单（Rust 端有全量清单用于保存后扫描）
const COMMON = new Set([
  "123456", "password", "12345678", "123456789", "qwerty", "abc123", "1234567",
  "password1", "12345", "1234567890", "qwertyuiop", "iloveyou", "111111", "123123",
  "admin", "letmein", "1234", "dragon", "master", "sunshine", "princess", "welcome",
  "login", "passw0rd", "123qwe", "654321", "1qaz2wsx", "zxcvbnm", "000000",
  "test123", "demo", "guest", "root", "123321", "666666", "888888", "5201314",
]);

/** 估算密码熵（bits）并映射为 0-4 分 + 破解时间文案（离线 10G/s 假设）。 */
export function estimateStrength(pw: string): Strength {
  if (!pw) return { score: 0, label: LABELS[0], crackTime: "—" };
  if (COMMON.has(pw.toLowerCase()))
    return { score: 0, label: "极弱", crackTime: "立即" };

  let charset = 0;
  if (/[a-z]/.test(pw)) charset += 26;
  if (/[A-Z]/.test(pw)) charset += 26;
  if (/[0-9]/.test(pw)) charset += 10;
  if (/[^a-zA-Z0-9]/.test(pw)) charset += 33;

  let entropy = pw.length * Math.log2(charset || 1);
  // 模式惩罚：连续重复 / 循环数字 / 单一字符集
  if (/(.)\1{2,}/.test(pw)) entropy *= 0.7;
  if (/(\d{2,})\1/.test(pw)) entropy *= 0.7;
  if (/^[a-z]+$/.test(pw) || /^[A-Z]+$/.test(pw) || /^\d+$/.test(pw)) entropy *= 0.8;

  const score: Strength["score"] =
    entropy >= 100 ? 4 : entropy >= 70 ? 3 : entropy >= 45 ? 2 : entropy >= 28 ? 1 : 0;
  return { score, label: LABELS[score], crackTime: fmtSeconds(Math.pow(2, entropy) / 1e10) };
}

function fmtSeconds(s: number): string {
  if (s < 1) return "毫秒级";
  if (s < 60) return `${Math.round(s)} 秒`;
  if (s < 3600) return `${Math.round(s / 60)} 分钟`;
  if (s < 86400) return `${Math.round(s / 3600)} 小时`;
  if (s < 86400 * 365) return `${Math.round(s / 86400)} 天`;
  if (s < 86400 * 365 * 1000) return `${Math.round(s / 86400 / 365)} 年`;
  return `${Math.round(s / 86400 / 365 / 1000)} 千年`;
}
