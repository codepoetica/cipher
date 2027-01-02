// 品牌字形场提取:开元小篆字体 → src/lib/brand/glyph-field.json(2027-01-02 glyph-field spec)
// 数据源【评审裁决】:BYVoid/OpenCC data/dictionary/SealCharacters.txt(kSEAL_MCJK,UCD UAX #60)
//   —— 与上游 glyph 文件同一码位体系(密=U+3EA75 已由 seal-mi 管线验证);
//   打包 LXGWSeal 为 239 字形 alpha 子集、缺 7/12 目标字,不可用。
// 码位解析:反向解析 SealCharacters.txt(seal-char\tmodern-char),取每现代字的最低码位(說文头字)。
// 缺字回退【作者裁定】:简体缺字走繁体替代(簡/隱/機/書),仍缺跳过并打印清单;不做楷体混排。
// 归一化:每字形 viewBox 线性映射到 0 0 100 100(等比、居中)。仅支持绝对 M/L/C/Z(mi 管线同款)。
// 用法:node scripts/extract-glyph-field.mjs(需网络;构建/测试管线不依赖本脚本)。
import { writeFileSync } from "node:fs";

const GLYPH_BASE = "https://raw.githubusercontent.com/frankslin/kaiyuan-small-seal-font/main/glyphs";
const SEAL_TXT = "https://raw.githubusercontent.com/BYVoid/OpenCC/master/data/dictionary/SealCharacters.txt";
const OUT = new URL("../src/lib/brand/glyph-field.json", import.meta.url).pathname;

// 作者裁定的字符集:简体优先、繁体回退(JSON 的 char 恒记简体原字)
const CHARSET = [
  { char: "玄", fallback: "玄" },
  { char: "简", fallback: "簡" },
  { char: "隐", fallback: "隱" },
  { char: "密", fallback: "密" },
  { char: "碑", fallback: "碑" },
  { char: "文", fallback: "文" },
  { char: "书", fallback: "書" },
  { char: "机", fallback: "機" },
  { char: "古", fallback: "古" },
  { char: "奥", fallback: "奧" },
  { char: "語", fallback: "語" },
];

async function fetchText(url) {
  // raw 域不稳时自动降级 api.github.com(base64 contents 端点;仅适用于公开仓库文件)
  const tryUrls = [url];
  const m = url.match(/^https:\/\/raw\.githubusercontent\.com\/([^/]+)\/([^/]+)\/(?:main\/)?(.+)$/);
  if (m) tryUrls.push(`https://api.github.com/repos/${m[1]}/${m[2]}/contents/${m[3]}`);
  for (const u of tryUrls) {
    try {
      const res = await fetch(u, { signal: AbortSignal.timeout(20000) });
      if (!res.ok) continue;
      if (u.includes("api.github.com")) {
        const json = await res.json();
        return Buffer.from(json.content, "base64").toString("utf-8");
      }
      return await res.text();
    } catch {
      /* 下一通道 */
    }
  }
  throw new Error(`全部通道失败: ${url}`);
}

// 反向解析 SealCharacters.txt:modern char → 升序印章码位列表(頭字在前)
async function loadReverseMap() {
  const text = await fetchText(SEAL_TXT);
  const rev = new Map();
  for (const line of text.split("\n")) {
    const m = line.match(/^(\S+)\t(\S+)\s*$/); // 印章字符多为星面代理对,须 \S+ 而非单码元 \S
    if (!m) continue;
    const cp = m[1].codePointAt(0);
    const modern = m[2];
    if (!rev.has(modern)) rev.set(modern, []);
    rev.get(modern).push(cp);
  }
  for (const list of rev.values()) list.sort((a, b) => a - b);
  return rev;
}

// 字 → 码位 hex;先查本字,miss 查繁体回退;取最低码位(說文头字)
function resolveCodepoint(rev, char, fallback) {
  for (const cand of [char, fallback].filter((v, i, a) => a.indexOf(v) === i)) {
    const list = rev.get(cand);
    if (list?.length) return { hex: list[0].toString(16).toUpperCase(), used: cand, total: list.length };
  }
  return null;
}

// SVG → path d;仅支持绝对 M/L/C/Z,遇未知命令报错跳过该字
function extractD(svg) {
  const m = svg.match(/\bd="([^"]+)"/);
  if (!m) throw new Error("svg 无 path d");
  const d = m[1];
  // 白名单校验:小写相对命令(m/l/s/t 等)混入会让仿射归一化产出 NaN——直接拒绝该字形
  if (/[^\sMLCZz0-9.,+-]/.test(d)) throw new Error("含非绝对 MLCZ 命令或非法字符");
  return d;
}

function viewBoxOf(svg) {
  const m = svg.match(/viewBox="([\d.eE+-]+)\s+([\d.eE+-]+)\s+([\d.eE+-]+)\s+([\d.eE+-]+)"/);
  if (!m) throw new Error("svg 无 viewBox");
  return { x: +m[1], y: +m[2], w: +m[3], h: +m[4] };
}

// 仿射归一化:vbRect → 0 0 100 100(等比、居中)
function normalize(d, vb) {
  const S = 100 / Math.max(vb.w, vb.h);
  const TX = 50 - S * (vb.x + vb.w / 2);
  const TY = 50 - S * (vb.y + vb.h / 2);
  let out = "";
  for (const m of d.matchAll(/([MLCZz])([^MLCZz]*)/g)) {
    const cmd = m[1];
    if (cmd === "Z" || cmd === "z") {
      out += "Z";
      continue;
    }
    const nums = m[2].trim().length ? m[2].trim().split(/[\s,]+/).map(Number) : [];
    const fixed = [];
    for (let i = 0; i < nums.length; i += 2) {
      fixed.push(+(nums[i] * S + TX).toFixed(2), +(nums[i + 1] * S + TY).toFixed(2));
    }
    out += cmd + fixed.join(" ");
  }
  return out;
}

console.log("== 品牌字形场提取 ==");
const rev = await loadReverseMap();
console.log("SealCharacters 反向映射:", rev.size, "个现代字");

const chars = [];
const missing = [];
for (const entry of CHARSET) {
  const resolved = resolveCodepoint(rev, entry.char, entry.fallback);
  if (!resolved) {
    missing.push(`${entry.char}(本字与回退 ${entry.fallback} 均不在 kSEAL_MCJK)`);
    continue;
  }
  try {
    const svg = await fetchText(`${GLYPH_BASE}/u${resolved.hex}.svg`);
    const d = normalize(extractD(svg), viewBoxOf(svg));
    chars.push({ char: entry.char, codepoint: resolved.hex, d, advance: 100 });
    console.log(`✓ ${entry.char} → u${resolved.hex}(${resolved.used},${resolved.total} 形)`);
  } catch (e) {
    missing.push(`${entry.char} → u${resolved.hex}: ${e.message}`);
  }
}

for (const m of missing) console.log("✗ 缺字:", m);
if (chars.length === 0) throw new Error("零字形提取成功,中止落盘");

const out = {
  source: {
    upstream: GLYPH_BASE,
    sealData: SEAL_TXT,
    codepointRule: "OpenCC SealCharacters.txt(kSEAL_MCJK)反向解析,取每字最低码位;简体缺字按作者裁定走繁体替代,仍缺跳过(简/奥 实测缺席)",
    extractedAt: new Date().toISOString().slice(0, 10),
    missing,
  },
  chars,
};
writeFileSync(OUT, JSON.stringify(out));
console.log(`== 完成:${chars.length} 字 → ${OUT}(${(JSON.stringify(out).length / 1024).toFixed(1)}KB) ==`);
