// 一次性提取脚本:開元小篆「密」字形 → src/lib/brand/seal-mi.json(2027-01-02 seal-mi spec)
// 来源:frankslin/kaiyuan-small-seal-font,glyphs/u3EA75.svg,SIL OFL 1.1。
// 码位推导:seal-map.json(OpenSmallSealConverter)說文序 mcjk 数组,0x3D000 + idx(密 U+5BC6)=U+3EA75;
// 双向验证:印 → U+3EA10 恰为打包 LXGWSeal 已有字形。
// 用法:node scripts/extract-seal-mi.mjs(优先复用 /tmp/mi-seal-path.txt,缺失时网络拉取)。
import { writeFileSync, existsSync, readFileSync } from "node:fs";

const OUT = new URL("../src/lib/brand/seal-mi.json", import.meta.url).pathname;

// 1. 取原始 path(原始字形 viewBox 0 -880 1000 1000)
let d;
if (existsSync("/tmp/mi-seal-path.txt")) {
  d = readFileSync("/tmp/mi-seal-path.txt", "utf8").trim();
} else {
  const res = await fetch(
    "https://raw.githubusercontent.com/frankslin/kaiyuan-small-seal-font/main/glyphs/u3EA75.svg"
  );
  const svg = await res.text();
  d = svg.match(/\bd="([^"]+)"/)[1];
}

// 2. 仿射归一化到 64 视窗:原始 bbox (269,-760)-(731,1),居中 (32,32),边长 36
const S = 36 / 761;
const TX = 32 - S * 500; // 500 = bbox 中心 x
const TY = 32 - S * -379.5; // -379.5 = bbox 中心 y

// 绝对 M/L/C/Z:逐命令处理,命令内数字两两成对(x,y),全部乘仿射
let out = "";
for (const m of d.matchAll(/([MLCZz])([^MLCZz]*)/g)) {
  const cmd = m[1];
  const nums = m[2].trim().length ? m[2].trim().split(/[\s,]+/).map(Number) : [];
  if (cmd === "Z" || cmd === "z") {
    out += "Z";
    continue;
  }
  const fixed = [];
  for (let i = 0; i < nums.length; i += 2) {
    fixed.push(
      +(nums[i] * S + TX).toFixed(3),
      +(nums[i + 1] * S + TY).toFixed(3)
    );
  }
  out += cmd + fixed.join(" ");
}

// 3. 校验 + 落盘
const all = out.match(/-?\d+\.?\d+/g).map(Number);
const xs = all.filter((_, i) => i % 2 === 0);
const ys = all.filter((_, i) => i % 2 === 1);
const bbox = [
  Math.min(...xs).toFixed(1),
  Math.min(...ys).toFixed(1),
  Math.max(...xs).toFixed(1),
  Math.max(...ys).toFixed(1),
];
console.log("normalized bbox [minx,miny,maxx,maxy]:", bbox);
if (Math.max(...xs) > 64 || Math.min(...xs) < 0 || Math.max(...ys) > 64 || Math.min(...ys) < 0) {
  throw new Error("normalized path out of 64 viewport");
}

const json = {
  source: "kaiyuan-small-seal-font u3EA75 (SIL OFL 1.1)",
  size: 36,
  d: out,
};
writeFileSync(OUT, JSON.stringify(json, null, 1) + "\n");
console.log("written:", OUT, "d.length:", out.length);
