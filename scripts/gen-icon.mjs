// 生成应用图标 src-tauri/icons/icon-1024.png：紫色渐变圆角底 + 白色 seal（转盘环 + 小篆「密」字形，与 Logo.svelte 64-viewBox 图形一致）。
// 本机无 librsvg，SVG→PNG 会退化成黑块，故直接光栅化；4× 超采样抗锯齿，纯 Node（zlib）编码 PNG。
// 改动图形请编辑本文件后重跑：
//   node scripts/gen-icon.mjs
//   npm run tauri icon src-tauri/icons/icon-1024.png
import { deflateSync } from "node:zlib";
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const TEAL = [74, 226, 205]; // 青绿:小篆「密」

// 字形真源（与 Logo.svelte 同源，禁在此文件内联第二份 path）
const sealMi = createRequire(import.meta.url)("../src/lib/brand/seal-mi.json");

const SS = 4; // 超采样倍数
const SIZE = 1024;
const GRID = SIZE * SS;

// 64-unit 视窗 → 1:1 全画布(2027-01-02 修正:旧 U=9.09/OX=221 把整组缩进 582px 盒子,是「表盘/字形偏小」的根因;用户最终定稿:纯底+小篆「密」,无表盘无指针点)
const U = 16 * SS;
const OX = 0;
const ux = (u) => OX + u * U;
const uy = (u) => OX + u * U;

// 背景圆角方块：占画布 92%（四周 4% 透明边距 → dock 里不显大一圈）
const BG_RECT = { x0: 25.6 * SS, x1: 998.4 * SS, y0: 25.6 * SS, y1: 998.4 * SS, r: 210 * SS };

const STROKE_HW = (3.4 / 2) * U; // 笔画半宽（现仅指转盘环笔宽换算基准，保留常量位）

const RING = { cx: 32, cy: 32, r: 27.5, hw: 1.5, start: (-55 * Math.PI) / 180, on: 150, off: 22.8 };

// ---- 小篆「密」字形：扁平化 + 逐行扫描线 span（nonzero）----
// d 为归一化 64 视窗绝对路径（M/L/C/Z），先扁平成像素坐标轮廓点集，再按行求 inside 区间
function parseAbsolute(d) {
  const contours = [];
  let cur = null;
  for (const m of d.matchAll(/([MLCZ])([^MLCZ]*)/g)) {
    const cmd = m[1];
    const n = m[2].trim().length ? m[2].trim().split(/[\s,]+/).map(Number) : [];
    if (cmd === "M") { cur = [[ux(n[0]), uy(n[1])]]; contours.push(cur); }
    else if (cmd === "L") { cur.push([ux(n[0]), uy(n[1])]); }
    else if (cmd === "C") {
      const [x0p, y0p] = cur[cur.length - 1];
      const [x1, y1, x2, y2, x3, y3] = [ux(n[0]), uy(n[1]), ux(n[2]), uy(n[3]), ux(n[4]), uy(n[5])];
      for (let i = 1; i <= 24; i++) {
        const t = i / 24, it = 1 - t;
        cur.push([
          it*it*it*x0p + 3*it*it*t*x1 + 3*it*t*t*x2 + t*t*t*x3,
          it*it*it*y0p + 3*it*it*t*y1 + 3*it*t*t*y2 + t*t*t*y3,
        ]);
      }
    } else if (cmd === "Z") { cur = null; }
  }
  return contours;
}
// 图标内字形缩至 28px(Logo.svelte 用 36px;此处缩放不回写真源)
const GLYPH_SCALE = 44 / 36;
const CONTOURS = parseAbsolute(sealMi.d).map((c) =>
  c.map(([x, y]) => [GRID / 2 + (x - GRID / 2) * GLYPH_SCALE, GRID / 2 + (y - GRID / 2) * GLYPH_SCALE])
);
// 每行(超采样 y)的 inside 区间表：行中心 yc=y+0.5 处求交叉，winding 非 0 即 inside
const GLYPH_SPANS = (() => {
  const edges = [];
  for (const c of CONTOURS) {
    for (let i = 0; i < c.length; i++) {
      const [x0, y0] = c[i], [x1, y1] = c[(i + 1) % c.length];
      if (y0 !== y1) edges.push([y0, y1, x0, x1]);
    }
  }
  const rows = [];
  for (let y = 0; y < GRID; y++) {
    const yc = y + 0.5;
    const xs = [];
    for (const [y0, y1, x0, x1] of edges) {
      if ((y0 <= yc && y1 > yc) || (y1 <= yc && y0 > yc)) {
        const dir = y1 > y0 ? 1 : -1;
        xs.push([x0 + ((yc - y0) * (x1 - x0)) / (y1 - y0), dir]);
      }
    }
    xs.sort((p, q) => p[0] - q[0]);
    const spans = [];
    let wind = 0, start = 0;
    for (const [x, dir] of xs) {
      if (wind === 0) start = x;
      wind += dir;
      if (wind === 0) spans.push([start, x]);
    }
    rows.push(spans);
  }
  return rows;
})();
function glyphAlpha(px, py) {
  const spans = GLYPH_SPANS[py | 0];
  if (!spans) return 0;
  for (const [a, b] of spans) if (px >= a && px < b) return 1;
  return 0;
}

// 渐变：深色 Steel 底 #1c2030 → #181c2a → #131622（对角，近纯色）
const STOPS = [
  [0.0, [43, 56, 86]],
  [1.0, [27, 36, 58]],
];
function gradColor(t) {
  if (t <= 0) return STOPS[0][1];
  if (t >= 1) return STOPS[STOPS.length - 1][1];
  for (let i = 0; i < STOPS.length - 1; i++) {
    const [t0, c0] = STOPS[i], [t1, c1] = STOPS[i + 1];
    if (t >= t0 && t <= t1) {
      const k = (t - t0) / (t1 - t0);
      return [c0[0] + (c1[0] - c0[0]) * k, c0[1] + (c1[1] - c0[1]) * k, c0[2] + (c1[2] - c0[2]) * k];
    }
  }
  return STOPS[0][1];
}

function inRoundedRect(px, py) {
  const ex = Math.abs(px - GRID / 2) - (BG_RECT.x1 - GRID / 2 - BG_RECT.r);
  const ey = Math.abs(py - GRID / 2) - (BG_RECT.y1 - GRID / 2 - BG_RECT.r);
  if (ex <= 0 && ey <= 0) return true;
  const dx = ex > 0 ? ex : 0, dy = ey > 0 ? ey : 0;
  return dx * dx + dy * dy <= BG_RECT.r * BG_RECT.r;
}

function ringAlpha(px, py) {
  const dx = ux(RING.cx) - px, dy = uy(RING.cy) - py;
  const d = Math.hypot(dx, dy);
  if (Math.abs(d - RING.r * U) > RING.hw * U) return 0;
  const phi = Math.atan2(dy, dx);
  let s = (RING.start - phi) % (2 * Math.PI);
  if (s < 0) s += 2 * Math.PI;
  return (s * RING.r * U) % ((RING.on + RING.off) * U) < RING.on * U ? 0.9 : 0;
}

function circleAlpha(px, py, cx, cy, r, alpha) {
  return Math.hypot(ux(cx) - px, uy(cy) - py) <= r * U ? alpha : 0;
}


/** 单个超采样像素的 [r,g,b,a]:底色 → 亮青元素,边缘由平均采样得到 AA */
function sample(px, py) {
  if (!inRoundedRect(px, py)) return [0, 0, 0, 0];
  const t = ((px - BG_RECT.x0) + (py - BG_RECT.y0)) / (2 * (BG_RECT.x1 - BG_RECT.x0));
  let [r, g, b] = gradColor(t);
  // 合成:底色 → 亮青元素(指针点 + 小篆「密」)
  const fg = glyphAlpha(px, py) ? 1 : 0;
  if (fg > 0) {
    r = r * (1 - fg) + TEAL[0] * fg;
    g = g * (1 - fg) + TEAL[1] * fg;
    b = b * (1 - fg) + TEAL[2] * fg;
  }
  return [r, g, b, 255];
}

const raw = Buffer.alloc(SIZE * SIZE * 4);
for (let oy = 0; oy < SIZE; oy++) {
  for (let ox = 0; ox < SIZE; ox++) {
    let r = 0, g = 0, b = 0, a = 0;
    const px0 = ox * SS, py0 = oy * SS;
    for (let sy = 0; sy < SS; sy++) {
      for (let sx = 0; sx < SS; sx++) {
        const [cr, cg, cb, ca] = sample(px0 + sx, py0 + sy);
        r += cr; g += cg; b += cb; a += ca;
      }
    }
    const n = SS * SS, i = (oy * SIZE + ox) * 4;
    raw[i] = Math.round(r / n); raw[i + 1] = Math.round(g / n);
    raw[i + 2] = Math.round(b / n); raw[i + 3] = Math.round(a / n);
  }
}

// ---- PNG 编码（8-bit RGBA，filter=0）----
const CRC_TABLE = new Int32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  CRC_TABLE[n] = c;
}
function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}
const scan = Buffer.alloc(SIZE * (1 + SIZE * 4));
for (let y = 0; y < SIZE; y++) {
  const row = y * (1 + SIZE * 4);
  scan[row] = 0; // filter None
  raw.copy(scan, row + 1, y * SIZE * 4, (y + 1) * SIZE * 4);
}
const ihdr = Buffer.alloc(13);
ihdr.writeUInt32BE(SIZE, 0);
ihdr.writeUInt32BE(SIZE, 4);
ihdr[8] = 8; ihdr[9] = 6; // 8-bit RGBA
const png = Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  chunk("IHDR", ihdr),
  chunk("IDAT", deflateSync(scan, { level: 9 })),
  chunk("IEND", Buffer.alloc(0)),
]);

const out = fileURLToPath(new URL("../src-tauri/icons/icon-1024.png", import.meta.url));
writeFileSync(out, png);

// 自检：角落透明、渐变角有紫、中心笔画区有白
let alphaSum = 0;
for (let y = 0; y < SIZE; y += 8) for (let x = 0; x < SIZE; x += 8) alphaSum += raw[(y * SIZE + x) * 4 + 3];
const corner = raw[(0 * SIZE + 0) * 4 + 3];
const tl = [raw[0 * 4 + 0], raw[1 * 4 + 1], raw[2 * 4 + 2]]; // 背景左上
const mid = raw[(512 * SIZE + 512) * 4];
console.log(`written ${out}`);
console.log(`alpha-mean(8px 采样)≈${(alphaSum / ((SIZE / 8) * (SIZE / 8)) / 255).toFixed(3)} 角落alpha=${corner} 背景左上=rgb(${tl}) 中心红=${mid}`);
if (corner !== 0) throw new Error("角落应透明");
