/** 拼音搜索键（全拼 + 首字母 + 音节表），供列表搜索/速查面板复用。 */
import { pinyin } from "pinyin-pro";

export function pinyinKeys(s: string): { full: string; initial: string; syl: string[] } {
  try {
    const arr = pinyin(s, { toneType: "none", type: "array", nonZh: "consecutive" });
    const full = arr.join("").toLowerCase();
    const initial = pinyin(s, { toneType: "none", pattern: "first" }).toLowerCase();
    return { full, initial, syl: arr.map((x) => x.toLowerCase()) };
  } catch {
    return { full: "", initial: "", syl: [] };
  }
}
