/** V41：搜索语法解析——主搜索框支持 category:/favorite:/weak 等记号。
 * 语法记号不参与客户端文本匹配（仅纯文本部分），语法过滤由 MainContent.visible() 客户端完成。
 * 纯语法无文本时 text 为空串，取全量供客户端过滤。
 * Task 4：在同一解析器之上提供记号视图（searchTokens / removeSearchToken / formatSearchToken），
 * 供 UI 渲染可逐个移除的条件标签——只有这一份解析逻辑，不存在第二份 parser。 */

/** 健康词固定顺序：插入建议与记号渲染都用它保证稳定排序 */
export const HEALTH_WORDS = ["weak", "expired", "reused", "similar", "stale", "pwned", "http"] as const;
const HEALTH_WORD_SET = new Set<string>(HEALTH_WORDS);

export interface ParsedQuery {
  /** 剥离语法记号后的纯文本（小写、空格连接），发后端做字面检索 */
  text: string;
  category: string | null;
  favorite: boolean | null;
  health: Set<string>;
}

export function parseSearchQuery(q: string): ParsedQuery {
  const parts = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const text: string[] = [];
  let category: string | null = null;
  let favorite: boolean | null = null;
  const health = new Set<string>();
  for (const p of parts) {
    if (p.startsWith("category:")) {
      category = p.slice("category:".length);
    } else if (p === "favorite:true" || p === "favorite:1") {
      favorite = true;
    } else if (p === "favorite:false" || p === "favorite:0") {
      favorite = false;
    } else if (HEALTH_WORD_SET.has(p)) {
      health.add(p);
    } else {
      text.push(p);
    }
  }
  return { text: text.join(" "), category, favorite, health };
}

/** 类型化搜索记号（Task 4）：把当前查询拆成可单独移除的条件标签 */
export type SearchToken =
  | { kind: "category"; value: string }
  | { kind: "favorite"; value: boolean }
  | { kind: "health"; value: string };

/** 当前生效的类型化记号，全部派生自 parseSearchQuery。
 * 固定顺序：category → favorite → health（health 按 HEALTH_WORDS 声明序）。 */
export function searchTokens(q: string): SearchToken[] {
  const r = parseSearchQuery(q);
  const out: SearchToken[] = [];
  if (r.category !== null) out.push({ kind: "category", value: r.category });
  if (r.favorite !== null) out.push({ kind: "favorite", value: r.favorite });
  for (const w of HEALTH_WORDS) {
    if (r.health.has(w)) out.push({ kind: "health", value: w });
  }
  return out;
}

/** 记号的规范写法：插入建议文案、标签文案与移除改写共用，避免多处拼串不一致 */
export function formatSearchToken(t: SearchToken): string {
  switch (t.kind) {
    case "category":
      return `category:${t.value}`;
    case "favorite":
      return t.value ? "favorite:true" : "favorite:false";
    case "health":
      return t.value;
  }
}

/** 记号在原始查询中的候选写法（大小写不敏感匹配）：favorite 兼容数字形式 */
function tokenMatchTargets(t: SearchToken): string[] {
  const canonical = formatSearchToken(t).toLowerCase();
  if (t.kind !== "favorite") return [canonical];
  return t.value ? [canonical, "favorite:1"] : [canonical, "favorite:0"];
}

/** 从原始查询移除一个记号（只去掉首个匹配词），保留自由文本与其余记号原文。
 * 未命中时原样返回，不做任何归一化改写。 */
export function removeSearchToken(q: string, token: SearchToken): string {
  const targets = new Set(tokenMatchTargets(token));
  const parts = q.split(/\s+/);
  let removed = false;
  const kept: string[] = [];
  for (const w of parts) {
    if (!removed && targets.has(w.toLowerCase())) {
      removed = true;
      continue;
    }
    kept.push(w);
  }
  return removed ? kept.join(" ") : q;
}
