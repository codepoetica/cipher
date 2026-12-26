import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { ICONS } from "./icon-paths";
import { ENTRY_TEMPLATES } from "$lib/entry-templates";
import { entryTypeMeta } from "$lib/entry-fields";

function collectSvelte(dir = resolve(process.cwd(), "src")): string[] {
  const out: string[] = [];
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) out.push(...collectSvelte(p));
    else if (e.name.endsWith(".svelte")) out.push(p);
  }
  return out;
}

describe("icon-paths 图标字典", () => {
  it("包含全部 UI 新增与补全字形，且值为内部 SVG 片段", () => {
    const required = [
      "book", "list", "external-link", "keyboard",
      "user", "credit-card", "file-text", "sliders", "link", "repeat", "unlock", "check-circle", "more",
    ];
    for (const key of required) {
      expect(ICONS[key], `缺少字形 ${key}`).toBeTruthy();
      expect(ICONS[key]).not.toContain("<svg");
    }
  });

  it("所有 .svelte 静态 <Icon name=\"…\"> 引用都能在字典中命中（不渲染空 SVG）", () => {
    const missing: string[] = [];
    for (const file of collectSvelte()) {
      const text = readFileSync(file, "utf-8");
      for (const m of text.matchAll(/<Icon\b[^>]*?\bname="([^"]+)"/g)) {
        if (!ICONS[m[1]]) missing.push(`${m[1]} (${file})`);
      }
    }
    expect(missing).toEqual([]);
  });
});


describe("动态图标注册表不渲染空 SVG", () => {
  it("模板图标与 entryTypeMeta 图标均在 ICONS 中命中", () => {
    for (const t of ENTRY_TEMPLATES) {
      expect(ICONS[t.icon], `模板 ${t.type} 图标 ${t.icon} 缺失`).toBeTruthy();
    }
    for (const type of ["note", "card", "identity"]) {
      const meta = entryTypeMeta({ entry_type: type, notes: "x", title: "t", custom_fields: [] });
      expect(meta?.icon).toBeTruthy();
      expect(ICONS[meta!.icon], `entryTypeMeta(${type}) 图标 ${meta?.icon} 缺失`).toBeTruthy();
    }
  });
});
