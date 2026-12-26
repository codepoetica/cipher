/**
 * 密语 · 二维码动态流传输核心（发送端 + 接收端共用）。
 *
 * 协议（自研极简容器，QPM2，24 字节帧头）：
 *   [magic 4B "QPM2"][symbolSize u16][containerLength u32][flags 1B]
 *   [containerCrc u32][frameSeq u32][frameCrc u32][payload…]
 *   flags bit0 = compressed，bit1 = isText
 *   payload = RaptorQ 原始包（encodeRaptorQPackets 产物，@raptorqr/core MIT）。
 *
 * 设计要点：
 * - RaptorQ 无帧级校验，被篡改帧会被接受 → 接收端必须做整体 CRC-32 校验
 * - 4d 加固：每帧带 frameSeq + frameCrc，接收端逐帧校验，被篡改/受干扰的
 *   帧在进入解码器前被丢弃并计数（信道完整性可观测，替代"坏帧混入污染还原"）
 * - 帧交错（source/repair 均匀混排）提升抗相机连续丢帧能力
 * - 传输内容为密文（加密备份 bytes），QR 流中旁人扫到也无法解密
 */
import { Decompress } from "fflate";
import { preprocessPayload } from "@raptorqr/core/sender/preprocess_payload";
import { encodeRaptorQPackets, RaptorQWasmDecoder } from "@raptorqr/core/fec/raptorq_wasm";
import { classifyRaptorQPackets } from "@raptorqr/core/sender/raptorq_packetizer";
import { createQRTransferProfile } from "@raptorqr/core/protocol/profiles";

/** F17：RaptorQ 容器/符号长度上界（64 MiB / 64 KiB），防不可信 meta 触发超大分配 */
const MAX_CONTAINER_LENGTH = 64 * 1024 * 1024;
const MAX_SYMBOL_SIZE = 64 * 1024;
/** F16：解压输出上界 */
const MAX_INFLATE_OUT = 64 * 1024 * 1024;

/** 光学传输 meta 合法性校验：containerLength/symbolSize 越界直接丢弃该帧 */
export function metaSane(meta: OpticalMeta): boolean {
  return (
    meta.containerLength >= 1 &&
    meta.containerLength <= MAX_CONTAINER_LENGTH &&
    meta.symbolSize >= 4 &&
    meta.symbolSize <= MAX_SYMBOL_SIZE
  );
}

/** 限流解压：输出累计超过 maxOut 立即抛错，杜绝 zip bomb 耗尽内存 */
export function inflateBounded(data: Uint8Array, maxOut: number): Uint8Array {
  const d = new Decompress();
  const chunks: Uint8Array[] = [];
  let total = 0;
  d.ondata = (chunk) => {
    total += chunk.length;
    if (total > maxOut) throw new Error("解压数据超过安全上限");
    chunks.push(chunk);
  };
  d.push(data, true);
  const out = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.length;
  }
  return out;
}

/** 帧容器 magic（"QPM2"，4d 新增逐帧 seq/CRC 后协议版本升级，旧 QPM1 帧被丢弃） */
export const FRAME_MAGIC = 0x514d5032; // QPM2
export const FRAME_HEADER_BYTES = 24;
/** 帧内 frameSeq/frameCrc 字段偏移（紧接 containerCrc 之后） */
export const FRAME_SEQ_OFFSET = 15;
export const FRAME_CRC_OFFSET = 19;
/** 默认档位：V30-L。符号大小 = 帧容量 - 容器头（帧总长须 ≤ maxPacketSize） */
export const DEFAULT_SYMBOL_SIZE =
  createQRTransferProfile(30, "L").maxPacketSize - FRAME_HEADER_BYTES;
export const DEFAULT_REPAIR_PERCENT = 35;

/**
 * 自适应符号大小：数据小时用小版本（QR 模块少、手机好扫），数据大时升版本控制帧数。
 * 规则：从 V5 起取首个「总帧数 ≤ 60」的最小版本；数据超大时兜底 V30。
 * 例：400B → V5（37 模块，~6 帧）；10KB → V10（57 模块，~50 帧）；200KB → V30（保持）。
 */
export function pickOpticalSymbolSize(dataLength: number): number {
  for (let version = 5; version <= 30; version++) {
    const cap = createQRTransferProfile(version, "L").maxPacketSize - FRAME_HEADER_BYTES;
    const frames = Math.ceil(dataLength / cap) * (1 + DEFAULT_REPAIR_PERCENT / 100);
    if (frames <= 60) return cap;
  }
  return DEFAULT_SYMBOL_SIZE;
}

export interface OpticalMeta {
  symbolSize: number;
  containerLength: number;
  compressed: boolean;
  isText: boolean;
  containerCrc: number;
  sourceCount: number;
  repairCount: number;
}

export interface PreparedTransfer {
  frames: Uint8Array[];
  meta: OpticalMeta;
  dataLength: number;
  totalBytes: number;
}

/** CRC-32（多项式 0xedb88320，与 QRFerry 同款） */
export function crc32(bytes: Uint8Array): number {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit += 1) crc = (crc >>> 1) ^ (0xedb88320 & -(crc & 1));
  }
  return (crc ^ 0xffffffff) >>> 0;
}

/** 均匀交错：把 repair 符号均匀插入 source 序列，抗连续丢帧 */
export function evenlyInterleave(source: number[], repair: number[]): number[] {
  if (source.length === 0) return [...repair];
  if (repair.length === 0) return [...source];
  const order: number[] = [];
  let ri = 0;
  let acc = 0;
  for (const si of source) {
    order.push(si);
    acc += repair.length;
    while (ri < repair.length && acc >= source.length) {
      order.push(repair[ri++]!);
      acc -= source.length;
    }
  }
  while (ri < repair.length) order.push(repair[ri++]!);
  return order;
}

function u16(bytes: Uint8Array, off: number, v: number) {
  bytes[off] = v & 0xff;
  bytes[off + 1] = (v >>> 8) & 0xff;
}
function u32(bytes: Uint8Array, off: number, v: number) {
  bytes[off] = v & 0xff;
  bytes[off + 1] = (v >>> 8) & 0xff;
  bytes[off + 2] = (v >>> 16) & 0xff;
  bytes[off + 3] = (v >>> 24) & 0xff;
}

/** 封装一帧：24B 头 + RaptorQ 原始包；seq 为帧序号，frameCrc 为该帧 payload 的 CRC-32 */
export function wrapFrame(packet: Uint8Array, meta: OpticalMeta, seq: number): Uint8Array {
  const frame = new Uint8Array(FRAME_HEADER_BYTES + packet.length);
  u32(frame, 0, FRAME_MAGIC);
  u16(frame, 4, meta.symbolSize);
  u32(frame, 6, meta.containerLength);
  frame[10] = (meta.compressed ? 1 : 0) | (meta.isText ? 2 : 0);
  u32(frame, 11, meta.containerCrc);
  u32(frame, FRAME_SEQ_OFFSET, seq);
  u32(frame, FRAME_CRC_OFFSET, crc32(packet));
  frame.set(packet, FRAME_HEADER_BYTES);
  return frame;
}

export interface ParsedFrame {
  meta: OpticalMeta;
  /** 帧序号（发送端播放顺序，4d 校验用） */
  seq: number;
  /** 该帧 payload 的 CRC-32（4d 校验用） */
  frameCrc: number;
  payload: Uint8Array;
}

/** 解析一帧；magic 不符返回 null（跨传输/旧协议帧） */
export function parseFrame(frame: Uint8Array): ParsedFrame | null {
  if (frame.length < FRAME_HEADER_BYTES) return null;
  const magic = (frame[0]! | (frame[1]! << 8) | (frame[2]! << 16) | (frame[3]! << 24)) >>> 0;
  if (magic !== FRAME_MAGIC) return null;
  const symbolSize = frame[4]! | (frame[5]! << 8);
  const containerLength =
    frame[6]! | (frame[7]! << 8) | (frame[8]! << 16) | (frame[9]! << 24);
  const containerCrc =
    (frame[11]! | (frame[12]! << 8) | (frame[13]! << 16) | (frame[14]! << 24)) >>> 0;
  const seq =
    frame[FRAME_SEQ_OFFSET]! |
    (frame[FRAME_SEQ_OFFSET + 1]! << 8) |
    (frame[FRAME_SEQ_OFFSET + 2]! << 16) |
    (frame[FRAME_SEQ_OFFSET + 3]! << 24);
  const frameCrc =
    (frame[FRAME_CRC_OFFSET]! |
      (frame[FRAME_CRC_OFFSET + 1]! << 8) |
      (frame[FRAME_CRC_OFFSET + 2]! << 16) |
      (frame[FRAME_CRC_OFFSET + 3]! << 24)) >>>
    0;
  return {
    meta: {
      symbolSize,
      containerLength,
      compressed: (frame[10]! & 1) === 1,
      isText: (frame[10]! & 2) === 2,
      containerCrc,
      sourceCount: 0,
      repairCount: 0,
    },
    seq,
    frameCrc,
    payload: frame.subarray(FRAME_HEADER_BYTES),
  };
}

/**
 * 发送端准备：压缩+编码+交错 → 帧序列。
 * data 为传输内容（加密备份 bytes / 文本）。
 */
export async function prepareOpticalTransfer(
  data: Uint8Array,
  opts: {
    isText?: boolean;
    filename?: string;
    mime?: string;
    symbolSize?: number;
    repairPercent?: number;
  } = {},
): Promise<PreparedTransfer> {
  const isText = opts.isText ?? false;
  const symbolSize = opts.symbolSize ?? DEFAULT_SYMBOL_SIZE;
  const repairPercent = opts.repairPercent ?? DEFAULT_REPAIR_PERCENT;
  const pre = preprocessPayload(data, isText, true, opts.filename, opts.mime);
  const packets = await encodeRaptorQPackets(pre.data, symbolSize, repairPercent);
  const cls = classifyRaptorQPackets(packets, pre.dataLength, symbolSize);
  const order = evenlyInterleave(cls.sourcePacketIndices, cls.repairPacketIndices);
  const meta: OpticalMeta = {
    symbolSize,
    containerLength: pre.dataLength,
    compressed: pre.isCompressed,
    isText,
    containerCrc: crc32(pre.data),
    sourceCount: cls.sourcePacketIndices.length,
    repairCount: cls.repairPacketIndices.length,
  };
  return {
    frames: order.map((i, seq) => wrapFrame(packets[i]!, meta, seq)),
    meta,
    dataLength: pre.dataLength,
    totalBytes: data.length,
  };
}

/**
 * 接收端：帧流 → RaptorQ 解码 → 完整数据 + CRC 校验。
 * valid=false 表示数据被损坏帧污染（应提示重试）。
 */
export class OpticalReceiver {
  private decoder: RaptorQWasmDecoder | null = null;
  private meta: OpticalMeta | null = null;
  private seen = new Set<string>();
  private total: number | null = null;
  /** 4d：帧级 CRC 校验失败的帧数（被干扰/篡改，已丢弃） */
  private failed = 0;

  /** 推送一帧；返回 null = 继续等待；返回对象 = 传输完成 */
  async push(frame: Uint8Array): Promise<{ data: Uint8Array; valid: boolean; meta: OpticalMeta } | null> {
    const parsed = parseFrame(frame);
    if (!parsed) return null; // 坏帧/跨传输
    // F17：meta 越界帧直接丢弃，不触发 RaptorQWasmDecoder 分配
    if (!metaSane(parsed.meta)) return null;
    if (!this.meta) {
      this.meta = parsed.meta;
      this.total = Math.max(
        1,
        Math.ceil(parsed.meta.containerLength / Math.max(1, parsed.meta.symbolSize - 4)),
      );
    } else if (
      parsed.meta.symbolSize !== this.meta.symbolSize ||
      parsed.meta.containerLength !== this.meta.containerLength ||
      parsed.meta.containerCrc !== this.meta.containerCrc
    ) {
      return null; // 不同的传输混入
    }
    // 4d：逐帧 CRC 校验，被干扰/篡改的帧在进入解码器前丢弃并计数
    if (crc32(parsed.payload) !== parsed.frameCrc) {
      this.failed += 1;
      return null;
    }
    // 去重：RaptorQ Payload ID 前 4 字节（block + ESI）
    const key =
      parsed.payload.length >= 4
        ? `${parsed.payload[0]}:${parsed.payload[1]}:${parsed.payload[2]}:${parsed.payload[3]}`
        : "short";
    if (this.seen.has(key)) return null;
    this.seen.add(key);

    this.decoder ??= await RaptorQWasmDecoder.create(
      this.meta.containerLength,
      this.meta.symbolSize,
    );
    try {
      const solved = this.decoder.push(parsed.payload);
      if (solved) {
        return {
          data: solved,
          valid: crc32(solved) === this.meta.containerCrc,
          meta: this.meta,
        };
      }
    } catch {
      // WASM 对畸形包抛错：忽略该帧，继续等待
    }
    return null;
  }

  /** 预计总帧数（用于接收进度条） */
  get totalFrames(): number | null {
    return this.total;
  }

  /** 已收到的唯一帧数 */
  get receivedFrames(): number {
    return this.seen.size;
  }

  /** 4d：帧级 CRC 校验失败的帧数（信道完整性指标） */
  get failedFrames(): number {
    return this.failed;
  }
}

/**
 * 还原 preprocess 包装：解压 + 剥 filename/mime 前缀。
 * 返回原始 payload（二进制文件）或文本、以及文件名/MIME。
 */
export function undoPreprocess(
  data: Uint8Array,
  meta: OpticalMeta,
): { payload: Uint8Array; filename: string; mime: string } {
  const bytes = meta.compressed ? inflateBounded(data, MAX_INFLATE_OUT) : data;
  if (meta.isText) {
    return { payload: bytes, filename: "", mime: "text/plain" };
  }
  // 二进制带 [1B nameLen][name][1B mimeLen][mime][payload] 前缀
  const nameLen = bytes[0]!;
  if (bytes.length < 2 || 1 + nameLen >= bytes.length) {
    return { payload: bytes, filename: "", mime: "" }; // 畸形前缀：整体当载荷返回
  }
  const mimeLen = bytes[1 + nameLen]!;
  if (2 + nameLen + mimeLen > bytes.length) {
    return { payload: bytes, filename: "", mime: "" };
  }
  const filename = new TextDecoder().decode(bytes.subarray(1, 1 + nameLen));
  const mime = new TextDecoder().decode(bytes.subarray(2 + nameLen, 2 + nameLen + mimeLen));
  return { payload: bytes.subarray(2 + nameLen + mimeLen), filename, mime };
}
