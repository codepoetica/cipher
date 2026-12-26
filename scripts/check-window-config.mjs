// 模拟 Tauri 的 RFC 7396 (JSON Merge Patch) 配置合并，断言窗口尺寸/标题未被平台配置冲掉
import { readFileSync } from "node:fs";
const [, , platformPath] = process.argv;
const base = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
const plat = JSON.parse(readFileSync(platformPath, "utf8"));
function merge(a, b) {
  if (b && typeof b === "object" && !Array.isArray(b)) {
    const out = { ...a };
    for (const k of Object.keys(b)) out[k] = merge(a?.[k], b[k]);
    return out;
  }
  return b;
}
const w = merge(base, plat).app.windows[0];
const ok = w.width === 1200 && w.height === 900 && w.label === "main" && w.title === "密语" && w.backgroundColor === "#0e0f1a";
console.log(ok ? "PASS" : "FAIL", JSON.stringify(w));
process.exit(ok ? 0 : 1);
