import type { CustomField } from "$lib/types";
import { applyTemplate, ENTRY_TEMPLATES } from "./entry-templates";

/** 条目类型常量（与后端 entry_type 字符串一致；"" 视为登录） */
export const ENTRY_TYPES = ["login", "note", "card", "identity"] as const;
export type EntryType = (typeof ENTRY_TYPES)[number];

/** 类型显示名（UI 标签）——T2 起从 entry-templates 派生，用户可见名单一事实源 */
export const ENTRY_TYPE_LABELS: Record<string, string> = Object.fromEntries(
  ENTRY_TEMPLATES.map((t) => [t.type, t.label]),
);

/** 是否登录类条目（""/login/未知 均为登录降级） */
export function isLogin(e: { entry_type?: string | null }): boolean {
  return !e.entry_type || e.entry_type === "login" || !(ENTRY_TYPES as readonly string[]).includes(e.entry_type);
}

/** 主字段/类型元信息提取所需的最小条目结构（Entry 与 SafeEntry 均满足）。
 *  SafeEntry 的 password 类型字段已脱敏为 "••••••"，但 text/url 字段透传，
 *  因此卡号/姓名/备注等主字段展示逻辑对两者等价。 */
export interface EntryLike {
  entry_type?: string | null;
  title: string;
  notes: string;
  custom_fields?: FieldLike[];
}

/** 自定义字段的最小结构（Entry.CustomField 与 SafeEntry.SafeCustomField 均满足） */
export interface FieldLike {
  label: string;
  value: string;
  field_type: string;
}

export function typeLabel(t: string | undefined): string {
  return ENTRY_TYPE_LABELS[t ?? ""] ?? "登录";
}

/** 新建时按类型预填的 custom_fields（登录/空/未知类型返回空数组）。
 *  T2 起 entry-templates.ts 是字段骨架的单一事实源，这里只做转发——
 *  既有 import 方（EntryForm 等）签名不变。 */
export function templateFields(t: string): CustomField[] {
  const tpl = ENTRY_TEMPLATES.find((x) => x.type === t);
  if (!tpl) return [];
  return applyTemplate(tpl).fields;
}

/** 类型化主字段：非登录条目取首个匹配 label 的 text 字段，回退第一个 text 字段；全 password 返回 undefined */
export function primaryField(e: EntryLike, label: string): FieldLike | undefined {
  if (isLogin(e)) return undefined;
  const fields = e.custom_fields ?? [];
  return (
    fields.find((f) => f.label === label && f.field_type !== "password") ??
    fields.find((f) => f.field_type !== "password")
  );
}

/** 卡号掩码展示：后 4 位明文、其余掩码，按 4 位分组；无卡号返回 null */
export function cardNumberMask(e: EntryLike): string | null {
  const card = primaryField(e, "卡号");
  if (!card?.value) return null;
  const digits = card.value.replace(/\D/g, "");
  if (!digits) return null;
  const tail = digits.slice(-4);
  // 掩码长度按 4 的倍数向上取整，保证后 4 位尾部总是落在独立完整分组（13/15 位卡号不再产生残缺尾组）
  const bullets = Math.max(4, Math.ceil(digits.length / 4) * 4 - 4);
  const masked = "•".repeat(bullets) + tail;
  return (masked.match(/.{1,4}/g) ?? [masked]).join(" ");
}

export interface EntryTypeMeta {
  icon: string;
  primary: string;
  copyLabel: string;
  copyValue: string;
}

/** 非登录条目的渲染元信息；登录/未知类型返回 null（走既有渲染） */
export function entryTypeMeta(e: EntryLike): EntryTypeMeta | null {
  if (isLogin(e)) return null;
  if (e.entry_type === "note") {
    const notes = e.notes ?? "";
    const snippet = notes.length > 40 ? `${notes.slice(0, 40)}…` : notes;
    return { icon: "file-text", primary: snippet, copyLabel: "复制备注", copyValue: notes };
  }
  if (e.entry_type === "card") {
    const card = primaryField(e, "卡号");
    const primary = cardNumberMask(e) ?? `${(e.custom_fields ?? []).length} 个字段`;
    return { icon: "credit-card", primary, copyLabel: "复制卡号", copyValue: card?.value ?? "" };
  }
  if (e.entry_type === "identity") {
    const name = primaryField(e, "姓名");
    return { icon: "user", primary: name?.value || e.title, copyLabel: "复制姓名", copyValue: name?.value ?? "" };
  }
  return null;
}
