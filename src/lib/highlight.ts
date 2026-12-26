export interface HighlightSegment {
  mark: boolean;
  text: string;
}

/** 命中关键词的高亮片段（大小写不敏感）。无命中时返回整段非高亮。
 * 返回结构化片段而非 HTML，调用方用文本插值渲染，杜绝 {@html} 注入。 */
export function highlightSegments(text: string, q: string): HighlightSegment[] {
  if (!q) return [{ mark: false, text }];
  const i = text.toLowerCase().indexOf(q.toLowerCase());
  if (i < 0) return [{ mark: false, text }];
  return [
    { mark: false, text: text.slice(0, i) },
    { mark: true, text: text.slice(i, i + q.length) },
    { mark: false, text: text.slice(i + q.length) },
  ].filter((s) => s.text !== "");
}
