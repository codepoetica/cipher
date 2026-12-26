/** 恢复码字符集（与后端 ALPHABET 一致：去 I/O/0/1 易混字符） */
export const RECOVERY_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
/** 恢复码固定长度（与后端 CODE_LEN 一致） */
export const RECOVERY_CODE_LEN = 16;
/** 展示分组大小 */
export const RECOVERY_GROUP_SIZE = 4;

/** 归一化：去空白/连字符 → 转大写 → 仅保留字母表字符。用于提交与展示。 */
export function normalizeRecoveryCode(input: string): string {
  return input
    .replace(/[\s\-]/g, "")
    .toUpperCase()
    .split("")
    .filter((ch) => RECOVERY_ALPHABET.includes(ch))
    .join("");
}

/** 按 4 位分组展示（XXXX XXXX XXXX XXXX），空串返回空串 */
export function groupRecoveryCode(code: string): string {
  return code.match(new RegExp(`.{1,${RECOVERY_GROUP_SIZE}}`, "g"))?.join(" ") ?? "";
}

/** 输入中落在字母表外的字符（去空白/连字符后，去重），用于即时提示 */
export function invalidRecoveryChars(input: string): string[] {
  const cleaned = input.replace(/[\s\-]/g, "").toUpperCase();
  return [...new Set(cleaned.split("").filter((ch) => !RECOVERY_ALPHABET.includes(ch)))];
}
