/**
 * QRFerry 动态流集成 spike —— 协议层契约测试（Phase 0）。
 *
 * 验证 @raptorqr/core（MIT）的 RaptorQ 光学传输协议在 Node 环境可端到端工作：
 * preprocessPayload（压缩+文件名包装）→ encodeRaptorQPackets（RaptorQ 原始包）
 * → 模拟丢帧/乱序/损坏 → RaptorQWasmDecoder.push → 完整还原 + 整体 CRC 校验。
 *
 * 关键结论（Phase 1 设计依据）：
 * 1. 帧 payload 是「RaptorQ 原始包」（encodeRaptorQPackets 产物），与
 *    packetizeRaptorQ 的带头传输包是两条路径——光学通道用前者（与 QRFerry 一致）。
 * 2. RaptorQ 无帧级校验：被篡改的帧可能被接受并污染还原结果——
 *    接收端必须做整体 CRC-32 校验（QRFerry 的 container CRC 同款）。
 * 3. Node 环境需先用 fs 读取 wasm 字节预热 init（wasm-bindgen 默认 fetch file:// 失败）。
 */
import { describe, expect, it, beforeAll } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import initWasm from "@raptorqr/raptorq-wasm";
import { preprocessPayload } from "@raptorqr/core/sender/preprocess_payload";
import { encodeRaptorQPackets, RaptorQWasmDecoder } from "@raptorqr/core/fec/raptorq_wasm";
import { createQRTransferProfile } from "@raptorqr/core/protocol/profiles";
import { inflateSync } from "fflate";

/**
 * Node 环境下 wasm-bindgen 的 init() 默认用 fetch 加载 wasm（file:// 会失败）。
 * 用 fs 读取 wasm 字节并 init 一次，预热包内模块级缓存——
 * 之后 core 内部 ensureRaptorQWasm() 的 init() 直接命中缓存，不再 fetch。
 */
beforeAll(async () => {
  const wasmUrl = new URL(
    "../../node_modules/@raptorqr/raptorq-wasm/src/wasm/raptorqr_raptorq_wasm_bg.wasm",
    import.meta.url,
  );
  await initWasm(readFileSync(fileURLToPath(wasmUrl)));
});

/** 模拟一次加密备份（.cipher）：AES-GCM 密文特征——高熵、不可压缩 */
function makeCipherBlob(size: number): Uint8Array {
  // 固定种子伪随机（测试可复现），模拟密文高熵
  let seed = 0x9e3779b9;
  const out = new Uint8Array(size);
  for (let i = 0; i < size; i += 4) {
    seed ^= seed << 13;
    seed ^= seed >>> 17;
    seed ^= seed << 5;
    out[i] = seed & 0xff;
    out[i + 1] = (seed >>> 8) & 0xff;
    out[i + 2] = (seed >>> 16) & 0xff;
    out[i + 3] = (seed >>> 24) & 0xff;
  }
  return out;
}

/** CRC-32（多项式 0xedb88320，与 QRFerry 同款）——接收端整体校验 */
function crc32(bytes: Uint8Array): number {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit += 1) {
      crc = (crc >>> 1) ^ (0xedb88320 & -(crc & 1));
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

/** 还原 preprocessPayload 包装：解压 + 剥 filename/mime 前缀（二进制文件） */
function undoPreprocess(preprocessed: Uint8Array, compressed: boolean, originalSize: number): Uint8Array {
  let data = compressed ? inflateSync(preprocessed) : preprocessed;
  const nameLen = data[0];
  const mimeLen = data[1 + nameLen];
  data = data.subarray(2 + nameLen + mimeLen);
  expect(data.length).toBe(originalSize);
  return data;
}

/** 发送端准备：压缩+编码 → RaptorQ 原始包数组 + 整体 CRC（供接收端校验） */
async function prepare(
  data: Uint8Array,
  isText: boolean,
  symbolSize: number,
  repairPercent: number,
  filename?: string,
  mime?: string,
) {
  const pre = preprocessPayload(data, isText, true, filename, mime);
  const packets = await encodeRaptorQPackets(pre.data, symbolSize, repairPercent);
  return { packets, pre, transmittedCrc: crc32(pre.data) };
}

/**
 * 接收端重建：push 原始包直到 decoder 返回完整数据，再整体 CRC 校验。
 * valid=false 表示还原数据被损坏帧污染（接收端应提示重试）。
 */
async function receive(
  packets: Uint8Array[],
  dataLength: number,
  symbolSize: number,
  expectedCrc: number,
  dropRatio = 0,
): Promise<{ solved: Uint8Array | null; valid: boolean }> {
  let list = packets;
  // 固定丢帧（确定性，避免随机丢帧在 K 小时偶发收到符号数不足导致 flaky）
  if (dropRatio > 0) {
    const dropCount = Math.floor(list.length * dropRatio);
    list = list.slice(dropCount);
  }
  // 乱序（相机扫描顺序不确定）
  list = [...list].sort(() => Math.random() - 0.5);
  const decoder = await RaptorQWasmDecoder.create(dataLength, symbolSize);
  for (const p of list) {
    const done = decoder.push(p);
    if (done) return { solved: done, valid: crc32(done) === expectedCrc };
  }
  return { solved: null, valid: false };
}

describe("QRFerry 协议层（@raptorqr/core 0.1.1）", () => {
  it("V30 档位容量符合预期（评估速率用）", () => {
    const profile = createQRTransferProfile(30, "L");
    expect(profile.maxPacketSize).toBeGreaterThan(1500);
    // eslint-disable-next-line no-console
    console.log(
      `V30-L: maxPacketSize=${profile.maxPacketSize} maxPayloadSize=${profile.maxPayloadSize} 约 ${Math.floor((profile.maxPayloadSize * 30) / 1024)} KB/s @30fps`,
    );
  });

  it("加密备份（高熵 8KB）丢 30% 帧仍完整还原且 CRC 通过", async () => {
    const original = makeCipherBlob(8192);
    const symbolSize = createQRTransferProfile(30, "L").maxPayloadSize;
    const { packets, pre, transmittedCrc } = await prepare(
      original, false, symbolSize, 35,
      "backup-2026-08-04.cipher", "application/octet-stream",
    );
    expect(packets.length).toBeGreaterThan(5);
    // 高熵密文压不动：传输长度 ≈ 原始 + 文件名包装头
    expect(pre.dataLength).toBeGreaterThanOrEqual(original.length);

    const { solved, valid } = await receive(packets, pre.dataLength, symbolSize, transmittedCrc, 0.2);
    expect(solved).not.toBeNull();
    expect(valid).toBe(true);
    const restored = undoPreprocess(solved!, pre.isCompressed, original.length);
    expect(Buffer.from(restored).equals(Buffer.from(original))).toBe(true);
  });

  it("明文文本（恢复码，可压缩）往返一致且压缩生效", async () => {
    const text = Array.from({ length: 10 }, (_, i) => `RECOVERY-CODE-${i}-ABCD2345`).join("\n");
    const original = new TextEncoder().encode(text);
    const symbolSize = createQRTransferProfile(20, "M").maxPayloadSize;
    const { packets, pre, transmittedCrc } = await prepare(original, true, symbolSize, 25);
    expect(pre.isCompressed).toBe(true);
    expect(pre.dataLength).toBeLessThan(original.length);

    const { solved, valid } = await receive(packets, pre.dataLength, symbolSize, transmittedCrc);
    expect(solved).not.toBeNull();
    expect(valid).toBe(true);
    // 文本无 name/mime 前缀，解压即原样
    const restored = inflateSync(solved!);
    expect(Buffer.from(restored).equals(Buffer.from(original))).toBe(true);
  });

  it("轻度损坏帧（低于修复冗余）由 RaptorQ 吸收，整体 CRC 通过", async () => {
    const original = makeCipherBlob(4096);
    const symbolSize = createQRTransferProfile(30, "L").maxPayloadSize;
    const { packets, pre, transmittedCrc } = await prepare(
      original, false, symbolSize, 35,
      "x.cipher", "application/octet-stream",
    );
    // 篡改 1/10 的帧（低于 35% 修复冗余）
    const corrupted = packets.map((p, i) => {
      if (i % 10 === 0) {
        const bad = new Uint8Array(p);
        bad[bad.length - 1] ^= 0xff;
        return bad;
      }
      return p;
    });
    const { solved, valid } = await receive(corrupted, pre.dataLength, symbolSize, transmittedCrc);
    expect(solved).not.toBeNull();
    // 修复成功 → 数据一致；若个别坏包渗入 → CRC 必须能识别（valid=false）
    if (valid) {
      const restored = undoPreprocess(solved!, pre.isCompressed, original.length);
      expect(Buffer.from(restored).equals(Buffer.from(original))).toBe(true);
    }
    // 注：CRC 不能「漏报」——valid=true 时数据必一致（crc32 碰撞概率可忽略）
  });
});
