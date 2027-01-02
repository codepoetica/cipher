/**
 * Vault Steel 第二轮通用样式根因守护（审计 1/2 根因，防回归）。
 * 与 glass-tokens.test.ts 同为基于 CSS 文本切片的契约断言。
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const CSS = readFileSync(resolve(process.cwd(), "src/app.css"), "utf-8");

function ruleBody(selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const m = new RegExp(`^\\s*${escaped}\\s*\\{`, "m").exec(CSS);
  expect(m, `app.css 行首找不到选择器 ${selector}`).not.toBeNull();
  const open = CSS.indexOf("{", m!.index);
  const close = CSS.indexOf("}", open);
  return CSS.slice(open + 1, close);
}

describe("Vault Steel 第二轮通用样式根因", () => {
  it("button 基类复位原生外观与透明背景，且在 .btn-primary 定义之前", () => {
    const body = ruleBody("button");
    expect(body).toContain("background: transparent");
    expect(body).toMatch(/appearance:\s*none/);
    expect(body).toContain("white-space: nowrap");
    expect(body).toContain("color: inherit");
    const btnIdx = CSS.search(/^\s*button\s*\{/m);
    const primaryIdx = CSS.search(/^\.btn-primary\s*\{/m);
    expect(btnIdx).toBeGreaterThan(-1);
    expect(primaryIdx).toBeGreaterThan(btnIdx);
  });

  it("盾牌徽章层低于弹窗遮罩（z-index 40 < 60）", () => {
    expect(ruleBody(".mascot-layer.badge")).toContain("z-index: 40");
    expect(ruleBody(".modal-backdrop")).toContain("z-index: 60");
  });

  it("设置开关轨道 off 实底 --border-strong、on --accent，40×22 尺寸", () => {
    const off = ruleBody('.modal .check-row input[type="checkbox"]');
    expect(off).toContain("width: 40px");
    expect(off).toContain("height: 22px");
    expect(off).toContain("background: var(--border-strong)");
    const on = ruleBody('.modal .check-row input[type="checkbox"]:checked');
    expect(on).toContain("background: var(--accent)");
    expect(ruleBody(".check-row")).toContain("display: flex");
  });

  it("亮主题玻璃收敛为 ≥85% 白 + blur ≤8px（去灰蒙蒙）", () => {
    const m = /\[data-theme="light"\]\s*\{([\s\S]*?)\n\}/.exec(CSS);
    expect(m).not.toBeNull();
    const block = m![1];
    expect(block).toContain("--glass-alpha: 0.88");
    expect(block).toContain("--glass-blur: 8px");
    expect(block).toContain("--glass-frost: rgba(255, 255, 255, 0.5)");
  });

  it("EntryForm 滚动区独立、页脚静态实底不悬浮", () => {
    const scroll = ruleBody(".modal-scroll-body");
    expect(scroll).toContain("min-height: 0");
    expect(scroll).toContain("overflow-y: auto");
    expect(ruleBody(".entry-form-modal .form-foot")).toContain("position: static");
  });

  it("EntryCard 去除 emoji 徽标变体、悬停扫光伪元素与独立绿光晕选中", () => {
    expect(CSS.includes(".icon-badge.emoji")).toBe(false);
    expect(CSS.includes(".entry-card::after")).toBe(false);
    expect(ruleBody(".entry-card.selected")).toContain("var(--selection-bg-soft)");
    expect(ruleBody(".entry-card.selected")).not.toContain("var(--accent-text)");
    const lightM = /\[data-theme="light"\]\s*\{([\s\S]*?)\n\}/.exec(CSS);
    expect(lightM![1]).toContain("--selection-bg-soft:");
  });

  it("分类胶囊中性化、计数胶囊不占绿强调、密钥槽实底 --field", () => {
    expect(ruleBody(".meta-chip")).not.toContain("var(--accent-soft)");
    expect(ruleBody(".head-left .count")).not.toContain("var(--accent-soft)");
    expect(ruleBody(".secret-strip")).toContain("background: var(--field)");
    expect(ruleBody(".copy-btn")).not.toContain("background: var(--accent-soft)");
  });
});


describe("表单 textarea 与混合行控件布局", () => {
  it("textarea 纳入全局 --field 实底字段样式", () => {
    expect(CSS).toMatch(/input,\nselect,\ntextarea\s*\{[^}]*background:\s*var\(--field\)/);
  });

  it("含输入框的混合操作行 input 弹性伸展且按钮不收缩换行", () => {
    expect(ruleBody(".modal .row.input-row input")).toContain("min-width: 0");
    expect(ruleBody(".modal .row.input-row button")).toContain("flex: 0 0 auto");
  });
});
