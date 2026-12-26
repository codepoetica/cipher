/**
 * 液态玻璃令牌完整性守护(spec 2026-09-12 §8.1)。
 * 沿用 theme-invariant.test.ts 的文本断言风格:不解析 CSS,按锚点切片检查。
 * 防:①新增主题漏配令牌 ②已删除的僵尸令牌回归 ③配方块混入裸色值 ④缺 @supports 降级
 */
import { readFileSync, readdirSync } from "node:fs";
import { resolve } from "node:path";
import { describe, it, expect } from "vitest";

const CSS = readFileSync(resolve(process.cwd(), "src/app.css"), "utf-8");

/** 全套液态玻璃令牌(带冒号 = 定义侧;消费侧 var(--x) 不含冒号,不会误匹配) */
const GLASS_TOKENS = [
  "--glass-base-top:",
  "--glass-base-bottom:",
  "--glass-alpha:",
  "--glass-blur:",
  "--glass-saturate:",
  "--glass-frost:",
  "--glass-edge-hi:",
  "--glass-edge-lo:",
  "--glass-ring:",
  "--glass-shadow:",
  "--glass-noise-opacity:",
];

/** 主题块锚点 = 相邻两行 base 令牌:亮色三变体 top 同为 #ffffff,单行锚不足以唯一定位 */
function blockAnchor(top: string, bottom: string): string {
  return `--glass-base-top: ${top};\n  --glass-base-bottom: ${bottom};`;
}

const THEME_BLOCKS: Array<{ name: string; top: string; bottom: string; alpha: string }> = [
  { name: "暗色默认(:root)", top: "#1b2338", bottom: "#141b2e", alpha: "0.55" },
  { name: "light", top: "#ffffff", bottom: "#f5f7fa", alpha: "0.88" },
];

/** 切出某主题块自身的令牌区:起点回退到锚点行首;终点 = 下一个主题锚点(最后一个块以 @supports 为界) */
function blockSlice(anchor: string): string {
  const anchorStart = CSS.indexOf(anchor);
  expect(anchorStart, `app.css 找不到主题锚点 ${anchor}`).toBeGreaterThan(-1);
  const start = CSS.lastIndexOf("\n", anchorStart) + 1;
  const next = THEME_BLOCKS.map((b) => CSS.indexOf(blockAnchor(b.top, b.bottom), anchorStart + anchor.length))
    .filter((i) => i > start)
    .sort((a, b) => a - b)[0];
  const sup = CSS.indexOf("@supports", start);
  return CSS.slice(start, next ?? (sup === -1 ? CSS.length : sup));
}

/** 取选择器规则体(首个 "{" 到首个 "}");选择器须出现在行首,防子串误命中
 *  (开票⑤:如 .modal 误匹配 .modal-backdrop,或注释里的 .glass-surface 抢占首匹配) */
function ruleBody(selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const m = new RegExp(`^\\s*${escaped}`, "m").exec(CSS);
  expect(m, `app.css 行首找不到选择器 ${selector}`).not.toBeNull();
  const open = CSS.indexOf("{", m!.index);
  expect(open, `选择器 ${selector} 后缺少 {`).toBeGreaterThan(-1);
  const close = CSS.indexOf("}", open);
  return CSS.slice(open + 1, close);
}

/** 递归收集 src/ 下生产源码文本(排除 *.test.*) */
function collectSources(dir = resolve(process.cwd(), "src")): string[] {
  const out: string[] = [];
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = resolve(dir, e.name);
    if (e.isDirectory()) out.push(...collectSources(p));
    else if (/\.(css|ts|svelte)$/.test(e.name) && !e.name.includes(".test.")) {
      out.push(readFileSync(p, "utf-8"));
    }
  }
  return out;
}

describe("液态玻璃令牌完整性(spec 2026-09-12 §8.1)", () => {
  it("2 个主题块各自定义全套玻璃令牌（Vault Steel 收敛：深/亮）", () => {
    for (const b of THEME_BLOCKS) {
      const block = blockSlice(blockAnchor(b.top, b.bottom));
      for (const t of GLASS_TOKENS) {
        expect(block, `${b.name} 缺 ${t}`).toContain(t);
      }
    }
  });

  it("已删除的 --glass-edge-iris 不再出现在任何生产源码中", () => {
    for (const src of collectSources()) {
      expect(src.includes("--glass-edge-iris"), "僵尸令牌 --glass-edge-iris 回归").toBe(false);
    }
  });

  it(".glass-surface 配方块只引用令牌,不允许裸色值", () => {
    const body = ruleBody(".glass-surface");
    expect(body).toContain("var(--glass-blur)");
    expect(body).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    expect(body).not.toMatch(/rgba?\(/);
  });

  it("backdrop-filter 不支持时雾化纱退化为实底(spec §7)", () => {
    const i = CSS.indexOf("@supports not (backdrop-filter");
    expect(i, "缺少 @supports 降级块").toBeGreaterThan(-1);
    expect(CSS.slice(i, CSS.indexOf("}", i))).toContain("--glass-frost: var(--surface-solid)");
  });

  it("六个玻璃面板已迁移到统一配方,自身规则不再手写材质", () => {
    for (const sel of [".unlock {", ".sidebar {", ".modal {", ".pet-panel {", ".gallery-modal {", ".undo-toast {"]) {
      const body = ruleBody(sel);
      expect(body, `${sel} 残留 backdrop-filter(配方统一供给)`).not.toMatch(/backdrop-filter/);
      expect(body, `${sel} 残留 background(配方统一供给)`).not.toMatch(/background:/);
      expect(body, `${sel} 残留 box-shadow(配方统一供给)`).not.toMatch(/box-shadow/);
      expect(body, `${sel} 残留 border 声明(配方统一供给)`).not.toMatch(/(?:^|;)\s*border:/);
    }
  });

  it("search-row 凹陷槽明暗互换并引用玻璃 edge 令牌", () => {
    for (const sel of [".search-row", ".search-row:focus-within", ".search-row.drawer-open"]) {
      const body = ruleBody(sel);
      expect(body).toContain("inset 0 1px 0 var(--glass-edge-lo), inset 0 -1px 0 var(--glass-edge-hi)");
      expect(body, `${sel} 旧手写光影残留`).not.toContain("color-mix(in srgb, var(--text) 4%, transparent)");
    }
  });

  it("entry-card 实心化:普通描边替代玻璃发丝环(Vault Steel §3)", () => {
    const body = ruleBody(".entry-card");
    expect(body).toContain("border: 1px solid var(--border)");
    expect(body).toContain("var(--surface-elevated)");
    expect(body, "卡片不得挂 backdrop-filter").not.toContain("backdrop-filter");
    expect(CSS.includes(".entry-card::before"), "玻璃发丝环伪元素已随实心化删除").toBe(false);
    expect(CSS.includes(".entry-card:hover::before"), "hover 提亮规则应随 opacity 方案一并删除").toBe(false);
    expect(CSS.includes(".entry-card:hover"), "hover 提亮为 border-hover").toBe(true);
    expect(ruleBody(".entry-card:hover")).not.toMatch(/translateY/);
  });

  it("三个 scrim 模糊半径与新面板协调(spec §5.2)", () => {
    expect(ruleBody(".unlock-loading")).toContain("blur(6px)");
    expect(ruleBody(".privacy-mask")).toContain("blur(8px)");
    expect(ruleBody(".modal-backdrop")).toContain("blur(12px)");
  });
});

describe("玻璃底合成(spec 2026-09-12 liquid-glass-v2 §3.2)", () => {
  it("--glass-bg 全文件只在 :root 合成一次(12 主题不再各自写死)", () => {
    expect((CSS.match(/--glass-bg:/g) ?? []).length).toBe(1);
  });

  it(":root 合成公式 = 皮肤叠层 + color-mix(α) 渐变(规格落地形)", () => {
    const body = ruleBody(":root {");
    expect(body).toContain("linear-gradient(var(--skin-surface-overlay), var(--skin-surface-overlay))");
    expect(body).toContain(
      "color-mix(in srgb, var(--glass-base-top) calc(var(--glass-alpha) * 100%), transparent)",
    );
    expect(body).toContain(
      "color-mix(in srgb, var(--glass-base-bottom) calc(var(--glass-alpha) * 100%), transparent)",
    );
  });

  it("2 个主题块定义不透明 base 与主题档 alpha(暗 0.55 / 亮 0.88)", () => {
    for (const b of THEME_BLOCKS) {
      const block = blockSlice(blockAnchor(b.top, b.bottom));
      expect(block, `${b.name} 缺 base-top`).toContain(`--glass-base-top: ${b.top};`);
      expect(block, `${b.name} 缺 base-bottom`).toContain(`--glass-base-bottom: ${b.bottom};`);
      expect(block, `${b.name} 缺主题档 alpha`).toContain(`--glass-alpha: ${b.alpha};`);
    }
  });

  it("--glass-alpha 场景覆盖:移动档 0.85 / 无 backdrop-filter 回退 1", () => {
    // 文件头部另有一个 zoom-only 的同名 media 块(L9 区,先于 :root,放覆盖会被源序更高的 :root 反超),
    // 真正承载移动档 alpha 覆盖的是文件尾部的窄屏块,故取 lastIndexOf
    const mi = CSS.lastIndexOf("@media (max-width: 768px)");
    expect(mi, "缺少移动档覆盖块").toBeGreaterThan(-1);
    expect(CSS.slice(mi, mi + 300)).toContain("--glass-alpha: 0.85");
    const si = CSS.indexOf("@supports not (backdrop-filter");
    expect(si, "缺少 @supports 回退块").toBeGreaterThan(-1);
    expect(CSS.slice(si, si + 400)).toContain("--glass-alpha: 1");
  });

  it("五个面板选择器仍在 .glass-surface 配方组内(开票①:防被悄悄移出配方)", () => {
    const gi = CSS.indexOf(".glass-surface {");
    expect(gi, "配方组头丢失").toBeGreaterThan(-1);
    const head = CSS.slice(gi - 400, gi);
    for (const sel of [".unlock,", ".sidebar,", ".modal,", ".pet-panel,", ".gallery-modal,", ".undo-toast,"]) {
      expect(head, `${sel} 被移出配方组`).toContain(sel);
    }
  });
});

describe("配方组外玻璃底消费点审计(spec v2 §7:不允许半透明却无 blur 的裸透)", () => {
  const EXEMPT = [".search-hint", ".filter-drawer", ".check-row", ".cat-manage-item", ".dup-item"] as const;

  it("5 处小卡片消费点已显式豁免:实底 + 皮肤染色,不再依赖 --glass-bg", () => {
    for (const sel of EXEMPT) {
      const body = ruleBody(`${sel} {`);
      expect(body, `${sel} 仍消费 --glass-bg`).not.toContain("var(--glass-bg)");
      expect(body, `${sel} 缺豁免实底`).toContain("var(--surface-elevated)");
      expect(body, `${sel} 豁免后不得挂 blur`).not.toContain("backdrop-filter");
    }
  });
});

describe("窗口玻璃 vibrancy 作用域守护(spec 2026-09-13 §4/§7)", () => {
  it("body 背景透明化 color-mix 恰好一条,且只在 data-vibrancy 作用域内", () => {
    // 防:透明化泄漏到无前缀 body 规则 → Windows/iOS 页面被掏空(v2 走查 F 的天然豁免被破坏)
    const rules = [...CSS.matchAll(/([^{}]+)\{([^{}]*)\}/g)];
    const hits = rules.filter(
      ([, sel, body]) =>
        /(^|[\s,])body\s*$/.test(sel.trim()) && body.includes("color-mix(") && body.includes("transparent"),
    );
    expect(hits.length, "body 透明化规则应恰有一条").toBe(1);
    expect(hits[0][1]).toContain("data-vibrancy");
  });

  it("网格纹理减淡只存在于 data-vibrancy 作用域", () => {
    const i = CSS.indexOf("html[data-vibrancy='on'] body::before");
    expect(i, "缺 vibrancy 网格纹理块").toBeGreaterThan(-1);
    expect(CSS.slice(i, CSS.indexOf("}", i))).toMatch(/opacity:\s*(0|1|0?\.\d+)/);
  });

  it("零新自定义属性:不引入 --vibrancy 令牌(数值直写作用域块)", () => {
    expect(CSS).not.toContain("--vibrancy");
  });
});
