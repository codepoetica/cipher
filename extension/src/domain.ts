/**
 * 自动填充域名四层匹配的纯函数模块（扩展侧唯一匹配逻辑来源）。
 * `registrableDomain` 与 Rust `phish.rs::registrable_domain` 同语义（SLD_SECOND 集合镜像，改动需同步两端）。
 */

const SLD_SECOND = new Set(["com", "net", "org", "co"]);

/** 解析 URL：补全缺失 scheme；非法 URL 返回 null */
function parseUrl(raw: string): URL | null {
  const withScheme = raw.includes("://") ? raw : `https://${raw}`;
  try {
    return new URL(withScheme);
  } catch {
    return null;
  }
}

/** 归一化 host（含非默认端口，小写、去 www.）；hostname 为不含端口的小写主机名。解析失败两值均为空串。 */
export function normalizeHost(url: string): { host: string; hostname: string } {
  const u = parseUrl(url);
  if (!u) return { host: "", hostname: "" };
  const hostname = u.hostname.toLowerCase().replace(/^www\./, "");
  const host = u.host.toLowerCase().replace(/^www\./, "");
  return { host, hostname };
}

/** 注册域：末 2 段；倒数第二段属 com/net/org/co 时取末 3 段。镜像 phish.rs，输入应为不含端口的小写主机名。 */
export function registrableDomain(host: string): string {
  const parts = host.toLowerCase().split(".");
  if (parts.length >= 3 && SLD_SECOND.has(parts[parts.length - 2])) {
    return parts.slice(-3).join(".");
  }
  if (parts.length >= 2) return parts.slice(-2).join(".");
  return host.toLowerCase();
}

/**
 * 四层匹配：
 * 0=不匹配 1=全匹配(scheme+host+path) 2=不带协议(host+path) 3=二级域名(host 含端口) 4=一级域名(注册域相等且端口相等)。
 */
export function matchTier(entryUrl: string, pageUrl: string): 0 | 1 | 2 | 3 | 4 {
  const e = parseUrl(entryUrl);
  const p = parseUrl(pageUrl);
  if (!e || !p) return 0;
  const eN = normalizeHost(entryUrl);
  const pN = normalizeHost(pageUrl);
  if (!eN.host || !pN.host) return 0;

  if (eN.host === pN.host) {
    if (e.pathname === p.pathname) {
      return e.protocol === p.protocol ? 1 : 2;
    }
    return 3;
  }
  // tier 4：注册域相等 + 端口相等（端口归 "" 即默认，真实跨子域不受影响；localhost:3000 不匹配 localhost:8080）
  if (
    eN.hostname &&
    pN.hostname &&
    registrableDomain(eN.hostname) === registrableDomain(pN.hostname) &&
    e.port === p.port
  ) {
    return 4;
  }
  return 0;
}

/** 候选条目（仅需 url 字段的结构化形状） */
export interface UrlLike {
  url: string;
}

/** 从候选中取 tier 1–3 最高层者；同层取数组序第一个；无则 null。tier 4 由 pickRegistrableMatch 单独处理。 */
export function pickBestTier<T extends UrlLike>(candidates: T[], pageUrl: string): T | null {
  let best: T | null = null;
  let bestTier = 0;
  for (const c of candidates) {
    const t = matchTier(c.url, pageUrl);
    // tier 数值越小越精确（1>2>3），取最小有效层；brief 原为 `t > bestTier`（数值最大），与本文件测试互斥，已修正
    if (t >= 1 && t <= 3 && (bestTier === 0 || t < bestTier)) {
      best = c;
      bestTier = t;
    }
  }
  return best;
}

/** 取首个 tier 4（注册域相等）候选；无则 null。 */
export function pickRegistrableMatch<T extends UrlLike>(candidates: T[], pageUrl: string): T | null {
  return candidates.find((c) => matchTier(c.url, pageUrl) === 4) ?? null;
}
