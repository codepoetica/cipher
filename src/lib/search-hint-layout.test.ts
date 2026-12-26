import { readFileSync } from "node:fs";
import { parse } from "svelte/compiler";
import { describe, expect, it } from "vitest";

// 搜索区标记已于 sidebar-search-ux-redesign Task 4 整体下沉到 VaultToolbar（MainContent 仅挂载该组件），
// 浮动布局断言（结构 + app.css）随标记迁移，断言内容不变
const component = readFileSync(new URL("./components/entry/VaultToolbar.svelte", import.meta.url), "utf8");
const css = readFileSync(new URL("../app.css", import.meta.url), "utf8");
type AstNode = {
  type?: string;
  name?: string;
  attributes?: Array<{ type?: string; name?: string; value?: Array<{ type?: string; data?: string }> }>;
  children?: AstNode[];
  else?: AstNode;
};

function hasClass(node: AstNode, className: string): boolean {
  return node.type === "Element" && node.attributes?.some((attribute) =>
    attribute.type === "Attribute" &&
    attribute.name === "class" &&
    attribute.value?.some((value) => value.type === "Text" && value.data === className),
  ) === true;
}

function findClassDescendant(node: AstNode, className: string): AstNode | undefined {
  for (const child of [...(node.children ?? []), ...(node.else ? [node.else] : [])]) {
    if (hasClass(child, className)) return child;
    const descendant = findClassDescendant(child, className);
    if (descendant) return descendant;
  }
  return undefined;
}

const html = parse(component).html as AstNode;

describe("search hint floating layout", () => {
  it("anchors the hint outside normal document flow", () => {
    const anchor = findClassDescendant(html, "search-anchor");
    expect(anchor).toBeDefined();
    expect(findClassDescendant(anchor!, "search-hint")).toBeDefined();
    expect(css).toMatch(/\.search-anchor\s*\{[^}]*position:\s*relative;[^}]*z-index:\s*2;/s);
    expect(css).toMatch(
      /\.search-hint\s*\{[^}]*position:\s*absolute;[^}]*top:\s*calc\(100% \+ 6px\);[^}]*left:\s*0;[^}]*right:\s*0;[^}]*z-index:\s*1;[^}]*pointer-events:\s*none;/s,
    );
  });
});
