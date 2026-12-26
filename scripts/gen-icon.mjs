// 生成应用图标 src-tauri/icons/icon-1024.png：紫色渐变圆角底 + 白色 seal（转盘+解构「密」字，与 Logo.svelte 64-viewBox 图形一致）。
// 本机无 librsvg，SVG→PNG 会退化成黑块，故直接光栅化；4× 超采样抗锯齿，纯 Node（zlib）编码 PNG。
// 改动图形请编辑本文件后重跑：
//   node scripts/gen-icon.mjs
//   npm run tauri icon src-tauri/icons/icon-1024.png
import { deflateSync } from "node:zlib";
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const SS = 4; // 超采样倍数
const SIZE = 1024;
const GRID = SIZE * SS;

// 64-unit seal 坐标 → 像素：组变换 translate(221,221) scale(9.09)，再乘超采样
const U = 9.09 * SS;
const OX = 221 * SS;
const ux = (u) => OX + u * U;
const uy = (u) => OX + u * U;

// 背景圆角方块：占画布 92%（四周 4% 透明边距 → dock 里不显大一圈）
const BG_RECT = { x0: 41 * SS, x1: 983 * SS, y0: 41 * SS, y1: 983 * SS, r: 210 * SS };

const STROKE_HW = (3.4 / 2) * U; // 宀/山/心 笔画半宽

const RING = { cx: 32, cy: 32, r: 27.5, hw: 1.5, start: (-55 * Math.PI) / 180, on: 150, off: 22.8 };

const LINES = [
  [20.5, 24.5, 43.5, 24.5], // 宀 横
  [24.5, 19, 24.5, 22], // 宀 点
  [27, 35.5, 27, 43], // 山 左
  [32, 35.5, 32, 45.5], // 山 中
  [37, 35.5, 37, 43], // 山 右
];

// 宀 钩：M43.5 24.5 a7.2 7.2 0 0 1 -5.6 6.2 → 终点 (37.9,30.7)，sweep=1 圆心 (36.34,23.66)
const ARC = { cx: 36.34, cy: 23.66, r: 7.2 };
const ARC_A0 = Math.atan2(24.5 - ARC.cy, 43.5 - ARC.cx);
const ARC_A1 = Math.atan2(30.7 - ARC.cy, 37.9 - ARC.cx);

// 心：M27.5 45 Q32 49.5 36.5 45，采样为折线测距
function quadDist(px, py) {
  let best = Infinity;
  let px0 = 27.5, py0 = 45;
  for (let i = 1; i <= 24; i++) {
    const t = i / 24, it = 1 - t;
    const x = it * it * 27.5 + 2 * it * t * 32 + t * t * 36.5;
    const y = it * it * 45 + 2 * it * t * 49.5 + t * t * 45;
    best = Math.min(best, segDist(px, py, px0, py0, x, y));
    px0 = x; py0 = y;
  }
  return best;
}

function segDist(px, py, x0, y0, x1, y1) {
  const dx = x1 - x0, dy = y1 - y0;
  const L2 = dx * dx + dy * dy;
  let t = L2 ? ((px - x0) * dx + (py - y0) * dy) / L2 : 0;
  t = t < 0 ? 0 : t > 1 ? 1 : t;
  const qx = x0 + t * dx - px, qy = y0 + t * dy - py;
  return Math.hypot(qx, qy);
}

// 渐变：--accent #8577f0 → #6a5ce0 → --seal-deep #4c1d95（对角）
const STOPS = [
  [0.0, [133, 119, 240]],
  [0.55, [106, 92, 224]],
  [1.0, [76, 29, 149]],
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

function arcAlpha(px, py) {
  const dx = ux(ARC.cx) - px, dy = uy(ARC.cy) - py;
  const d = Math.hypot(dx, dy);
  if (Math.abs(d - ARC.r * U) > STROKE_HW) return 0;
  let ang = Math.atan2(dy, dx);
  if (ang < ARC_A0) ang += 2 * Math.PI;
  return ang <= ARC_A1 ? 1 : 0;
}

function circleAlpha(px, py, cx, cy, r, alpha) {
  return Math.hypot(ux(cx) - px, uy(cy) - py) <= r * U ? alpha : 0;
}

/** 单个超采样像素的 [r,g,b,a]（直线 alpha，边缘由平均采样得到 AA） */
function sample(px, py) {
  if (!inRoundedRect(px, py)) return [0, 0, 0, 0];
  const t = ((px - BG_RECT.x0) + (py - BG_RECT.y0)) / (2 * (BG_RECT.x1 - BG_RECT.x0));
  let [r, g, b] = gradColor(t);
  let a = 0;
  a = Math.max(a, ringAlpha(px, py));
  a = Math.max(a, circleAlpha(px, py, 52.5, 12.5, 2.8, 1));
  for (const [x0, y0, x1, y1] of LINES) {
    if (segDist(px, py, ux(x0), uy(y0), ux(x1), uy(y1)) <= STROKE_HW) { a = 1; break; }
  }
  if (a < 1) a = Math.max(a, arcAlpha(px, py));
  if (a < 1) a = Math.max(a, quadDist(px, py) <= STROKE_HW ? 1 : 0);
  a = Math.max(a, circleAlpha(px, py, 13.5, 46.5, 2.2, 0.85));
  a = Math.max(a, circleAlpha(px, py, 13.5, 51.5, 2.2, 0.85));
  a = Math.max(a, circleAlpha(px, py, 18, 51.5, 2.2, 0.85));
  if (a > 0) {
    r = r * (1 - a) + 255 * a;
    g = g * (1 - a) + 255 * a;
    b = b * (1 - a) + 255 * a;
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
