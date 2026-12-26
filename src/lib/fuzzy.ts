/** Levenshtein 编辑距离（朴素 DP，小规模查询足够） */
export function levenshtein(a: string, b: string): number {
  const m = a.length;
  const n = b.length;
  if (m === 0) return n;
  if (n === 0) return m;
  let prev: number[] = [];
  let curr = new Array(n + 1).fill(0);
  for (let j = 0; j <= n; j++) prev[j] = j;
  for (let i = 1; i <= m; i++) {
    curr[0] = i;
    for (let j = 1; j <= n; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      curr[j] = Math.min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
    }
    [prev, curr] = [curr, prev];
  }
  return prev[n];
}

/**
 * 模糊匹配：文本内存在与查询编辑距离 ≤ 阈值的子串即命中。
 * 长度 < 3 不做模糊（避免误报）；≥8 允许 2 处误差，否则 1 处。
 */
export function fuzzyMatch(text: string, query: string): boolean {
  const t = text.toLowerCase();
  const q = query.toLowerCase();
  if (t.includes(q)) return true;
  if (q.length < 3) return false;
  const maxDist = q.length >= 8 ? 2 : 1;
  const win = q.length + maxDist;
  for (let i = 0; i + q.length <= t.length; i++) {
    if (levenshtein(t.slice(i, i + win), q) <= maxDist) return true;
  }
  return false;
}
