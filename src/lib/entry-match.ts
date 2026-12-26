import type { SafeEntry } from "./types";
import { pinyinKeys } from "./pinyin";
import { fuzzyMatch } from "./fuzzy";

/** 命中信息,与 EntryCard.hit 契约一致。field ∈ title | pinyin-title | username | pinyin-username | url | notes | custom | category | key-algo | key-fingerprint | key-comment */
export interface EntryHit {
  field: string;
  query: string;
}

type PinyinKey = { full: string; initial: string; syl: string[] };

interface SearchableField {
  field: string;
  text: string;
}

/** 组装可搜字段：标题/用户名/网址/备注 + 自定义字段（标签恒搜，非 password 类型值可搜，V-49）+ 分类
    + 密钥元数据（spec 2026-08-28：搜索覆盖密钥的 algo/指纹/注释；仅 KeySecretView 元数据，无私钥本体） */
function fieldsOf(entry: SafeEntry): SearchableField[] {
  const labels = entry.custom_fields.map((f) => f.label);
  const values = entry.custom_fields.filter((f) => f.field_type !== "password").map((f) => f.value);
  const customText = [...labels, ...values].join(" ");
  return [
    { field: "title", text: entry.title },
    { field: "username", text: entry.username },
    { field: "url", text: entry.url },
    { field: "notes", text: entry.notes },
    ...(customText ? [{ field: "custom", text: customText }] : []),
    ...(entry.categories.length ? [{ field: "category", text: entry.categories.join(" ") }] : []),
    ...(entry.key
      ? [
          { field: "key-algo", text: entry.key.algo },
          { field: "key-fingerprint", text: entry.key.fingerprint },
          { field: "key-comment", text: entry.key.comment },
        ]
      : []),
  ];
}

/** 跨音节贪心匹配：音节可整段消费或跳过，末段允许前缀。
    处理 gonghang→工商银行（全拼 includes 会因中间隔了 shangyin 而不命中）。 */
function pinyinGreedy(syl: string[], q: string): boolean {
  let rest = q;
  let used = false;
  for (const s of syl) {
    if (rest === "") break;
    if (s.startsWith(rest)) {
      rest = "";
      used = true;
      break;
    }
    if (rest.startsWith(s)) {
      rest = rest.slice(s.length);
      used = true;
    }
  }
  return used && rest === "";
}

/** 单 token 判定：字段子串 → 拼音（纯 ASCII + CJK 标题）→ 模糊兜底 */
function matchToken(entry: SafeEntry, token: string, cache: Map<string, PinyinKey>): EntryHit | null {
  const q = token.toLowerCase();
  const fields = fieldsOf(entry);
  for (const f of fields) {
    if (f.text.toLowerCase().includes(q)) return { field: f.field, query: token };
  }
  const isAscii = /^[\x00-\x7F]+$/.test(q);
  if (isAscii && /[一-鿿]/.test(entry.title)) {
    let key = cache.get(entry.title);
    if (!key) {
      key = pinyinKeys(entry.title);
      cache.set(entry.title, key);
    }
    if (key.full.includes(q) || key.initial.includes(q) || pinyinGreedy(key.syl, q)) {
      return { field: "pinyin-title", query: token };
    }
  }
  for (const f of fields) {
    if (fuzzyMatch(f.text, token)) return { field: f.field, query: token };
  }
  return null;
}

/** 多词 AND：每个 token 都要命中；返回第一个 token 的命中供高亮 */
export function matchEntry(
  entry: SafeEntry,
  tokens: string[],
  pinyinCache: Map<string, PinyinKey>,
): EntryHit | null {
  let first: EntryHit | null = null;
  for (const t of tokens) {
    const hit = matchToken(entry, t, pinyinCache);
    if (!hit) return null;
    if (!first) first = hit;
  }
  return first;
}
