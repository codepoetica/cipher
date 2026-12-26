/** 表单分类 chip 列表：全局分类在前，其后按选择顺序追加已选但尚未持久化的新增分类。
    新分类保存时才由后端 note_categories 合并进 settings.categories，
    此函数保证编辑表单内新输入的分类即时可见、去重保序、跳过空串。 */
export function categoryChips(global: string[], selected: string[]): string[] {
  const seen = new Set(global);
  const out = [...global];
  for (const c of selected) {
    if (c && !seen.has(c)) {
      seen.add(c);
      out.push(c);
    }
  }
  return out;
}
