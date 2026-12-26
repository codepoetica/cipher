/** 知名网站品牌字母简称（离线、无网络请求、非 emoji）。
 * 匹配：标题 + URL 拼成小写文本做子串匹配，表序即优先级（具体的在前）。
 * 命中返回 1–2 位大写拉丁字母简称（UI 置于 --selection-tint 蓝系色块）；未命中返回 null（调用方回退标题首字）。
 * 中文品牌不强行造英文代号，返回 null 由调用方显示中文首字（如「微」「淘」），自然且可读。
 */
export const SITE_MONOGRAMS: [string, string][] = [
  // 开发 / 国际
  ["github", "GH"],
  ["stackoverflow", "SO"],
  ["gitlab", "GL"],
  ["docker", "DK"],
  ["npmjs", "N"],
  ["vercel", "V"],
  ["notion", "N"],
  ["figma", "F"],
  ["slack", "S"],
  ["openai", "O"],
  ["chatgpt", "C"],
  ["gmail", "G"],
  ["google", "G"],
  ["outlook", "O"],
  ["microsoft", "M"],
  ["icloud", "I"],
  ["apple", "A"],
  ["amazon", "A"],
  ["youtube", "Y"],
  ["netflix", "N"],
  ["spotify", "S"],
  ["telegram", "T"],
  ["discord", "D"],
  ["steam", "S"],
  ["twitter", "T"],
  ["x.com", "X"],
  ["facebook", "F"],
  ["instagram", "I"],
  ["linkedin", "L"],
  ["reddit", "R"],
  ["wikipedia", "W"],
  // 支持字母简称的国内服务域名/账号（中文关键词回退标题首字）
  ["qq", "Q"],
  ["bankofchina", "BC"],
  ["icbc", "IC"],
  ["cmbchina", "CB"],
  ["paypal", "P"],
  ["stripe", "S"],
];

/** 简称缓存：相同「标题+网址」只做一次子串扫描，未命中也缓存 */
const monogramCache = new Map<string, string | null>();

export function siteMonogram(title: string, url: string): string | null {
  const haystack = `${title} ${url}`.toLowerCase();
  const cached = monogramCache.get(haystack);
  if (cached !== undefined) return cached;
  for (const [key, monogram] of SITE_MONOGRAMS) {
    if (haystack.includes(key)) {
      monogramCache.set(haystack, monogram);
      return monogram;
    }
  }
  monogramCache.set(haystack, null);
  return null;
}
