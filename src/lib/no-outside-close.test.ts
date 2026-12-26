// src/lib/no-outside-close.test.ts
// 约定守护:浮层(遮罩)禁止「点外关闭」——遮罩起始标签内不得含 onclick=。
// 关闭途径只允许 Esc 与弹窗内关闭按钮(设计文档 2026-12-27-modal-close-sidebar-pin)。
// 静态扫描 .svelte 源码正则断言;新增弹窗若在遮罩上挂 onclick 会让本测试变红。
// 约定:守护正则假定 class 属性写在起始标签首属性位且前置属性值不含 `>`——新增遮罩时把 class 放首属性位即可被守护。
import { describe, expect, it } from "vitest";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

/** 守护的遮罩类名;点击即关闭的遮罩一律不得出现 */
const GUARDED_CLASSES = [
  "modal-backdrop",
  "pet-panel-backdrop",
  "drawer-backdrop",
  "settings-nav-backdrop",
  "quick-backdrop",
] as const;

/** 递归收集 dir 下全部 .svelte 文件路径 */
function listSvelteFiles(dir: string): string[] {
  const out: string[] = [];
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) out.push(...listSvelteFiles(p));
    else if (name.endsWith(".svelte")) out.push(p);
  }
  return out;
}

const SRC_DIR = join(import.meta.dirname, ".."); // src/lib/.. = src/
const FILES = listSvelteFiles(SRC_DIR);

describe("浮层禁止点外关闭(约定守护)", () => {
  it("扫描器健康:src 下 svelte 文件数量合理", () => {
    expect(FILES.length).toBeGreaterThan(30);
  });

  for (const cls of GUARDED_CLASSES) {
    it(`class 含 ${cls} 的起始标签内不含 onclick`, () => {
      const offenders: string[] = [];
      let total = 0;
      // 跨行匹配起始标签(标签属性可换行);class 实际写在首属性位,
      // 但 onclick 的箭头函数里也有 `>`,不能只按单行判断
      const tagRe = new RegExp(`<\\w+[^>]*\\bclass="[^"]*\\b${cls}\\b[^"]*"[^>]*>`, "gs");
      for (const f of FILES) {
        const text = readFileSync(f, "utf8");
        for (const m of text.matchAll(tagRe)) {
          total += 1;
          if (/\sonclick=/.test(m[0])) {
            const line = text.slice(0, m.index).split("\n").length;
            offenders.push(`${f.replace(SRC_DIR, "src")}:${line}`);
          }
        }
      }
      // 阳性对照:至少要扫到 1 个该类元素,防止正则失配导致空跑假绿
      expect(total).toBeGreaterThan(0);
      expect(offenders).toEqual([]);
    });
  }
});
