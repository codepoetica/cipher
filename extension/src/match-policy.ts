/**
 * 匹配分级与填充决策的纯函数模块(popup 与 content_script 共用的唯一决策来源)。
 *
 * - `classifyMatch`:单条目与当前页的匹配等级 exact(tier1–3,host 级命中)/ registrable(tier4,注册域回退)/ reject。
 * - `rankCandidates`:候选排序(spec 2026-09-02 §1):匹配等级 exact 恒先;同级内 星标 > 顶级域名条目 > 最近使用 > 数组序(稳定)。
 * - `chooseFill`:候选集合 → fill(best+candidates)/ reject。智能直填:不再强制弹面板,面板只作为切换入口。
 * - 候选只含安全元数据,绝不携带密码、备注、TOTP、历史记录或完整条目。
 */
import { matchTier, normalizeHost, registrableDomain } from "./domain.js";

/** 匹配等级:exact=host 级命中(tier1–3) registrable=注册域回退(tier4) reject=不匹配 */
export type MatchLevel = "exact" | "registrable" | "reject";

/** 安全元数据候选:可进 popup DOM / 页面内选择器的最大信息集 */
export interface SafeCandidate {
  id: string;
  title: string;
  username: string;
  url: string;
  category: string;
  favorite: boolean;
  lastUsedAt: number;
  match: MatchLevel;
}

export type FillDecision =
  | { kind: "fill"; best: SafeCandidate; candidates: SafeCandidate[] }
  | { kind: "reject" };

/** 决策输入的最小条目形状(search 返回的安全元数据即满足;与 NM JSON 同为 snake_case) */
export interface MatchableEntry {
  id: string;
  title: string;
  username: string;
  url: string;
  category: string;
  /** 非敏感排序字段;旧桌面端缺省 → false/0 兜底(spec 2026-09-02 §2) */
  favorite?: boolean;
  last_used_at?: number;
}

/** 单条目匹配等级:复用 domain.ts 四层匹配(tier1–3 → exact,tier4 → registrable,其余 reject) */
export function classifyMatch(entryUrl: string, pageUrl: string): MatchLevel {
  const tier = matchTier(entryUrl, pageUrl);
  if (tier >= 1 && tier <= 3) return "exact";
  if (tier === 4) return "registrable";
  return "reject";
}

/** 剥离为安全元数据:调用方传入完整条目也不会外泄敏感字段;缺失排序字段就地兜底 */
function toSafe(e: MatchableEntry, level: MatchLevel): SafeCandidate {
  return {
    id: e.id,
    title: e.title,
    username: e.username,
    url: e.url,
    category: e.category,
    favorite: e.favorite ?? false,
    lastUsedAt: e.last_used_at ?? 0,
    match: level,
  };
}

/** 顶级域名条目:host 即注册域(example.com ✓、icbc.com.cn ✓、mail.example.com ✗;单段 host 归 true 无害) */
function isDomainRoot(entryUrl: string): boolean {
  const hostname = normalizeHost(entryUrl).hostname;
  return hostname !== "" && registrableDomain(hostname) === hostname;
}

/**
 * 候选排序(spec 2026-09-02 §1):匹配等级 exact 恒先于 registrable;
 * 同级内 星标 > 顶级域名条目 > lastUsedAt > 数组序(稳定排序)。
 */
export function rankCandidates(candidates: SafeCandidate[]): SafeCandidate[] {
  const levelRank = (m: MatchLevel) => (m === "exact" ? 0 : 1);
  return candidates
    .map((c, i) => ({ c, i }))
    .sort((a, b) => {
      const lv = levelRank(a.c.match) - levelRank(b.c.match);
      if (lv !== 0) return lv;
      if (a.c.favorite !== b.c.favorite) return a.c.favorite ? -1 : 1;
      const ar = isDomainRoot(a.c.url);
      const br = isDomainRoot(b.c.url);
      if (ar !== br) return ar ? -1 : 1;
      if (a.c.lastUsedAt !== b.c.lastUsedAt) return b.c.lastUsedAt - a.c.lastUsedAt;
      return a.i - b.i;
    })
    .map((x) => x.c);
}

/**
 * 多轮搜索结果按 id 去重合并(保持首次出现顺序;排序交由 rankCandidates)。
 * 背景:桌面搜索是子串匹配,首轮按 host 搜可能与注册域搜索各命中一部分候选。
 */
export function dedupeById(groups: MatchableEntry[][]): MatchableEntry[] {
  const seen = new Set<string>();
  const out: MatchableEntry[] = [];
  for (const g of groups) {
    for (const e of g) {
      if (seen.has(e.id)) continue;
      seen.add(e.id);
      out.push(e);
    }
  }
  return out;
}

/**
 * 填充决策(spec 2026-09-02):
 * - 有可填充候选 → fill:best 为排序首位,candidates 为全部候选(已排序,供「切换账号」);
 * - 否则 reject(fail-closed,不出现任何填充入口)。
 * 不再有 chooser 强制分支:多候选/仅父域命中均直填 best,误选可切换。
 */
export function chooseFill(entries: MatchableEntry[], pageUrl: string): FillDecision {
  // 页面 URL 不可解析时直接拒绝:绝不带着未校验的 pageUrl 做匹配
  if (!pageUrl || normalizeHost(pageUrl).hostname === "") return { kind: "reject" };

  const candidates = rankCandidates(
    entries
      .map((e) => ({ e, level: classifyMatch(e.url, pageUrl) }))
      .filter((x) => x.level !== "reject")
      .map((x) => toSafe(x.e, x.level)),
  );
  if (candidates.length === 0) return { kind: "reject" };
  return { kind: "fill", best: candidates[0], candidates };
}

/** 该决策最终是否允许走到填充;reject 永不可填充 */
export function canFill(d: FillDecision): boolean {
  return d.kind !== "reject";
}

/**
 * 保存决策:提交捕获后决定提示「更新密码」还是「保存新卡片」。
 * - 同站(host 归一化后相等:小写、去 www.、忽略端口与路径)且同 username → update 该条目;
 * - 其余一律 new;页面域不可解析时 fail-closed 取 new(宁可多问一次,绝不误更新别站条目)。
 * 桌面端拿到 save 命令后按同一规则做最终裁决,扩展侧结论只用于展示文案。
 */
export type SavePlan = { kind: "update"; entry: MatchableEntry } | { kind: "new" };

export function planSaveAction(entries: MatchableEntry[], pageUrl: string, username: string): SavePlan {
  const key = normalizeHost(pageUrl).hostname;
  if (!key) return { kind: "new" };
  const hit = entries.find((e) => normalizeHost(e.url).hostname === key && e.username === username);
  return hit ? { kind: "update", entry: hit } : { kind: "new" };
}
