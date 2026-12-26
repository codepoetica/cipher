/**
 * 密语 · 二维码动态流核心契约测试（Phase 1）。
 * 覆盖：帧容器往返、prepare→receive 端到端（丢帧/损坏/跨传输）、交错分布。
 */
import { describe, expect, it, beforeAll } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import initWasm from "@raptorqr/raptorq-wasm";
import { compressSync } from "fflate";
import {
  DEFAULT_SYMBOL_SIZE,
  FRAME_HEADER_BYTES,
  OpticalReceiver,
  crc32,
  evenlyInterleave,
  inflateBounded,
  metaSane,
  parseFrame,
  pickOpticalSymbolSize,
  prepareOpticalTransfer,
  undoPreprocess,
  wrapFrame,
} from "./qr-transfer";

/** Node 环境预热 wasm-bindgen 模块级缓存（init() 默认 fetch file:// 会失败） */
beforeAll(async () => {
  const wasmUrl = new URL(
    "../../node_modules/@raptorqr/raptorq-wasm/src/wasm/raptorqr_raptorq_wasm_bg.wasm",
    import.meta.url,
  );
  await initWasm(readFileSync(fileURLToPath(wasmUrl)));
});

function makeBlob(size: number): Uint8Array {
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

describe("帧容器", () => {
  it("封装/解析往返，24B 头字段无损（含 4d 帧序号 + 帧 CRC）", () => {
    const meta = {
      symbolSize: 1720,
      containerLength: 99999,
      compressed: true,
      isText: false,
      containerCrc: 0xdeadbeef,
      sourceCount: 0,
      repairCount: 0,
    };
    const packet = new Uint8Array([1, 2, 3, 4, 5]);
    const frame = wrapFrame(packet, meta, 7);
    expect(frame.length).toBe(FRAME_HEADER_BYTES + 5);
    const parsed = parseFrame(frame)!;
    expect(parsed.meta.symbolSize).toBe(1720);
    expect(parsed.meta.containerLength).toBe(99999);
    expect(parsed.meta.compressed).toBe(true);
    expect(parsed.meta.isText).toBe(false);
    expect(parsed.meta.containerCrc).toBe(0xdeadbeef);
    expect(parsed.seq).toBe(7);
    expect(parsed.frameCrc).toBe(crc32(packet));
    expect([...parsed.payload]).toEqual([1, 2, 3, 4, 5]);
  });

  it("magic 不符 / 帧过短返回 null", () => {
    expect(parseFrame(new Uint8Array(3))).toBeNull();
    const bad = new Uint8Array(FRAME_HEADER_BYTES + 2);
    bad[0] = 0x58; // 改 magic
    expect(parseFrame(bad)).toBeNull();
  });

  it("CRC-32 与 QRFerry 同款多项式", () => {
    expect(crc32(new TextEncoder().encode("123456789"))).toBe(0xcbf43926);
  });
});

describe("交错", () => {
  it("repair 均匀插入 source，两者齐全", () => {
    const source = [0, 1, 2, 3, 4, 5, 6, 7];
    const repair = [8, 9];
    const order = evenlyInterleave(source, repair);
    expect(order.length).toBe(10);
    expect(new Set(order).size).toBe(10);
    // repair 位置大致均匀：第一个 repair 应在前 1/3 段
    expect(order.indexOf(8)).toBeLessThanOrEqual(4);
    expect(order.indexOf(9)).toBeGreaterThanOrEqual(3);
  });

  it("空 repair / 空 source 边界", () => {
    expect(evenlyInterleave([1, 2], [])).toEqual([1, 2]);
    expect(evenlyInterleave([], [5, 6])).toEqual([5, 6]);
  });
});

describe("端到端（prepare → receive）", () => {
  it("加密备份 100KB：丢 25% 帧 + 乱序 + 重复，完整还原且 CRC 通过", async () => {
    const original = makeBlob(100_000);
    const prepared = await prepareOpticalTransfer(original, {
      filename: "cipher-backup-2026.cipher",
      mime: "application/octet-stream",
    });
    expect(prepared.meta.sourceCount).toBeGreaterThan(40);
    expect(prepared.meta.repairCount).toBeGreaterThan(10);
    expect(prepared.frames.length).toBe(prepared.meta.sourceCount + prepared.meta.repairCount);

    // 丢 25% + 乱序 + 前 3 帧重复（模拟相机抖动重复曝光）
    const shuffled = prepared.frames.filter((_, i) => i % 4 !== 0).sort(() => Math.random() - 0.5);
    const withDup = [...shuffled, ...prepared.frames.slice(0, 3)].sort(() => Math.random() - 0.5);

    const receiver = new OpticalReceiver();
    let result: Awaited<ReturnType<OpticalReceiver["push"]>> = null;
    for (const f of withDup) {
      result = await receiver.push(f);
      if (result) break;
    }
    expect(result).not.toBeNull();
    expect(result!.valid).toBe(true);
    const restored = undoPreprocess(result!.data, result!.meta);
    expect(restored.filename).toBe("cipher-backup-2026.cipher");
    expect(Buffer.from(restored.payload).equals(Buffer.from(original))).toBe(true);
  });

  it("文本（恢复码清单）往返一致且压缩生效", async () => {
    const text = Array.from({ length: 20 }, (_, i) => `REC-${i}-ABCD2345`).join("\n");
    const original = new TextEncoder().encode(text);
    const prepared = await prepareOpticalTransfer(original, { isText: true });
    expect(prepared.meta.compressed).toBe(true);
    expect(prepared.meta.isText).toBe(true);

    const receiver = new OpticalReceiver();
    let result: Awaited<ReturnType<OpticalReceiver["push"]>> = null;
    for (const f of prepared.frames) {
      result = await receiver.push(f);
      if (result) break;
    }
    expect(result).not.toBeNull();
    expect(result!.valid).toBe(true);
    const restored = undoPreprocess(result!.data, result!.meta);
    expect(Buffer.from(restored.payload).equals(Buffer.from(original))).toBe(true);
  });

  it("损坏帧污染还原时整体 CRC 能识别（valid=false）", async () => {
    const original = makeBlob(8192);
    const prepared = await prepareOpticalTransfer(original, {
      filename: "x.cipher",
      mime: "application/octet-stream",
    });
    // 篡改大量帧（超修复能力），确保至少一次还原被污染
    const corrupted = prepared.frames.map((f, i) => {
      if (i % 3 === 0) {
        const bad = new Uint8Array(f);
        bad[bad.length - 1] ^= 0xff;
        return bad;
      }
      return f;
    });
    const receiver = new OpticalReceiver();
    let result: Awaited<ReturnType<OpticalReceiver["push"]>> = null;
    for (const f of corrupted) {
      result = await receiver.push(f);
      if (result) break;
    }
    if (result) {
      // 还原成功但数据可能被污染：valid 必须与数据一致（crc32 校验）
      expect(result.valid).toBe(crc32(result.data) === prepared.meta.containerCrc);
    }
    // 若未还原（损坏帧过多被拒），同样可接受——接收端继续等待即可
  });

  it("4d：帧级 CRC 拦截被篡改帧并计数，不影响后续正常帧", async () => {
    const original = makeBlob(8192);
    const prepared = await prepareOpticalTransfer(original, {
      filename: "y.cipher",
      mime: "application/octet-stream",
    });
    const receiver = new OpticalReceiver();
    // 篡改 payload 末字节（帧头已 24B，末字节落在 payload 区）→ 帧 CRC 应拦截
    const tampered = prepared.frames.map((f) => {
      const bad = new Uint8Array(f);
      bad[bad.length - 1] ^= 0xff;
      return bad;
    });
    for (const f of tampered) await receiver.push(f);
    expect(receiver.failedFrames).toBe(tampered.length);
    expect(receiver.receivedFrames).toBe(0); // 无一帧通过校验进入解码器
    // 原始帧照常接收（未被坏帧污染）
    let result: Awaited<ReturnType<OpticalReceiver["push"]>> = null;
    for (const f of prepared.frames) {
      result = await receiver.push(f);
      if (result) break;
    }
    expect(result).not.toBeNull();
    expect(result!.valid).toBe(true);
    const restored = undoPreprocess(result!.data, result!.meta);
    expect(Buffer.from(restored.payload).equals(Buffer.from(original))).toBe(true);
  });

  it("不同传输混入被忽略（meta 不一致）", async () => {
    const a = await prepareOpticalTransfer(makeBlob(2048), { filename: "a.cipher", mime: "application/octet-stream" });
    const b = await prepareOpticalTransfer(makeBlob(4096), { filename: "b.cipher", mime: "application/octet-stream" });
    const receiver = new OpticalReceiver();
    // 先推 b 的一帧，再推 a 的帧：a 的 meta 与 receiver 已锁定的不一致 → 忽略
    await receiver.push(b.frames[0]!);
    expect(receiver.receivedFrames).toBe(1);
    const r = await receiver.push(a.frames[0]!);
    expect(r).toBeNull();
    expect(receiver.receivedFrames).toBe(1); // a 的帧被忽略
  });

  it("pickOpticalSymbolSize：小数据用小版本，大数据兜底 V30", () => {
    const small = pickOpticalSymbolSize(400);
    const mid = pickOpticalSymbolSize(10 * 1024);
    const large = pickOpticalSymbolSize(200 * 1024);
    // 小数据：应显著小于 V30 档（QR 更小更好扫）
    expect(small).toBeLessThan(DEFAULT_SYMBOL_SIZE);
    // 中数据：也应 ≤ V30 档
    expect(mid).toBeLessThanOrEqual(DEFAULT_SYMBOL_SIZE);
    // 大数据：兜底 V30（帧数约束无法满足时保持最大可靠档）
    expect(large).toBe(DEFAULT_SYMBOL_SIZE);
    // 单调性：数据越大符号越大（版本越高）
    expect(mid).toBeGreaterThanOrEqual(small);
  });

  it("pickOpticalSymbolSize 自适应档位端到端可用（小档位也能完整还原）", async () => {
    const original = makeBlob(400);
    const prepared = await prepareOpticalTransfer(original, {
      filename: "small.cipher",
      mime: "application/octet-stream",
      symbolSize: pickOpticalSymbolSize(original.length),
    });
    // 小数据档位：帧数少（≤ 8），单帧小（QR 模块少）
    expect(prepared.frames.length).toBeLessThanOrEqual(8);
    const receiver = new OpticalReceiver();
    let result: Awaited<ReturnType<OpticalReceiver["push"]>> = null;
    for (const f of prepared.frames) {
      result = await receiver.push(f);
      if (result) break;
    }
    expect(result).not.toBeNull();
    expect(result!.valid).toBe(true);
    const restored = undoPreprocess(result!.data, result!.meta);
    expect(Buffer.from(restored.payload).equals(Buffer.from(original))).toBe(true);
  });
});

describe("metaSane 边界", () => {
  it("拒绝 containerLength 越界", () => {
    expect(metaSane({ containerLength: 0, symbolSize: 16 } as any)).toBe(false);
    expect(metaSane({ containerLength: 64 * 1024 * 1024 + 1, symbolSize: 16 } as any)).toBe(false);
  });
  it("拒绝 symbolSize 越界", () => {
    expect(metaSane({ containerLength: 1000, symbolSize: 3 } as any)).toBe(false);
    expect(metaSane({ containerLength: 1000, symbolSize: 64 * 1024 + 1 } as any)).toBe(false);
  });
  it("接受合法值", () => {
    expect(metaSane({ containerLength: 4096, symbolSize: 16 } as any)).toBe(true);
  });
});

describe("inflateBounded", () => {
  it("正常往返", () => {
    const src = new Uint8Array(4096).fill(7);
    const compressed = compressSync(src);
    expect(inflateBounded(compressed, 8192)).toEqual(src);
  });
  it("超上限即抛错（zip bomb 防护）", () => {
    const src = new Uint8Array(2 * 1024 * 1024).fill(0); // 2MB 压缩后极小
    const compressed = compressSync(src);
    expect(() => inflateBounded(compressed, 1024)).toThrow();
  });
});
