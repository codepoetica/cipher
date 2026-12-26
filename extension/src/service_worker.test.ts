/**
 * C1 回归：save（携带明文密码）在断连窗口绝不进入 pending 重试队列、
 * 绝不被自动补发；connect 同步抛错时队列即清即拒，不悬挂等待。
 * 端口存活时 save 正常直发（守护修复只收紧断连路径，不动正常路径）。
 */
import { describe, it, expect, vi, beforeEach } from "vitest";
import type { NmResponse } from "./types.js";

/** chrome.* 桩：记录所有 postMessage 帧、可注入 connect 抛错与断连 */
function installSwChrome() {
  const frames: any[] = []; // 全部历史 postMessage 载荷
  const ports: any[] = [];
  const portMsg: Array<[any, any]> = [];
  const portDisc: Array<[any, any]> = [];
  const runtimeMsg: any[] = [];
  const connectNative = vi.fn(() => {
    const port: any = {
      name: "nm",
      postMessage: vi.fn((m: any) => frames.push(m)),
      onMessage: { addListener: (f: any) => portMsg.push([port, f]) },
      onDisconnect: { addListener: (f: any) => portDisc.push([port, f]) },
    };
    ports.push(port);
    return port;
  });
  (globalThis as any).chrome = {
    runtime: {
      id: "test-ext-id",
      connectNative,
      sendMessage: vi.fn(),
      connect: vi.fn(() => ({ onDisconnect: { addListener: vi.fn() }, onMessage: { addListener: vi.fn() } })),
      onConnect: { addListener: vi.fn() },
      onMessage: { addListener: (f: any) => runtimeMsg.push(f) },
      lastError: null,
    },
    tabs: { query: vi.fn((_q: any, cb: any) => cb([])) },
  };
  return {
    frames,
    ports,
    portMsg,
    portDisc,
    runtimeMsg,
    /** 模拟当前端口断开 */
    disconnectLastPort() {
      for (const [p, f] of portDisc) if (p === ports[ports.length - 1]) f(p);
    },
    dispatch(msg: any): Promise<any> {
      return new Promise((resolve) => {
        runtimeMsg[0]?.(msg, { id: "test-ext-id" }, resolve);
      });
    },
  };
}

const SAVE_REQ = { cmd: "save", host: "https://example.com", username: "a", password: "plain-pw" };

/** 让最新端口对最旧的排队请求回一个响应（模拟桌面端按 FIFO 应答） */
function respondOnLastPort(h: ReturnType<typeof installSwChrome>, resp: NmResponse) {
  const last = h.ports[h.ports.length - 1];
  let answered = false;
  for (const [p, f] of h.portMsg) {
    if (p === last && !answered) {
      f(resp);
      answered = true;
    }
  }
  if (!answered) throw new Error("最新端口没有注册任何消息处理器");
}

async function settled() {
  await new Promise((r) => setTimeout(r, 20));
}

beforeEach(() => {
  vi.resetModules();
});

describe("service_worker save 断连 fail-closed", () => {
  it("断连窗口收到 save：立即失败应答，不建连不入队，重连后也绝不补发", async () => {
    const h = installSwChrome();
    await import("./service_worker.js");
    await settled();
    expect(h.ports.length).toBe(1); // 导入时初始化连接

    // 桌面断开
    h.disconnectLastPort();

    const resp = await h.dispatch(SAVE_REQ);
    await settled();

    expect(resp?.ok).toBe(false);
    expect(String(resp?.error)).toContain("断开");
    // 不为 save 触发任何重连
    expect(h.ports.length).toBe(1);
    // 全程没有任何一帧携带明文 save（含重连后的补发路径）
    expect(h.frames.filter((f) => f?.cmd === "save")).toHaveLength(0);
    // 队列里没有悬挂的 save：随后的普通请求照常工作且只发出该请求
    const pendingSearch = h.dispatch({ cmd: "search", query: "x" });
    await settled();
    respondOnLastPort(h, { ok: true, data: [] });
    const resp2 = await pendingSearch;
    expect(resp2?.ok).toBe(true);
    expect(h.frames.map((f) => f?.cmd)).toEqual(["search"]);
  });

  it("端口存活时 save 直发并按 FIFO 拿到响应（正常路径不受影响）", async () => {
    const h = installSwChrome();
    await import("./service_worker.js");
    await settled();

    const pendingResp = h.dispatch(SAVE_REQ);
    await settled();
    expect(h.frames.filter((f) => f?.cmd === "save")).toHaveLength(1);

    // 桌面端回包 → FIFO resolve 到本次调用方
    const [port] = h.ports;
    for (const [p, f] of h.portMsg) if (p === port) f({ ok: true } as NmResponse);
    const resp = await pendingResp;
    expect(resp.ok).toBe(true);
  });

  it("connect 同步抛错（桌面缺失）：队列即清即拒，恢复后只发新请求、不补发陈旧项", async () => {
    const h = installSwChrome();
    const mod = await import("./service_worker.js");
    void mod;
    await settled();

    // 断开后让下一次 connectNative 抛错
    h.disconnectLastPort();
    // 找到底层 connectNative：经 chrome.runtime.connectNative 注入替换一次抛错
    const native = (globalThis as any).chrome.runtime.connectNative;
    native.mockImplementationOnce(() => {
      throw new Error("Native host has exited");
    });

    const resp = await Promise.race([
      h.dispatch({ cmd: "status" }),
      new Promise((r) => setTimeout(() => r("TIMEOUT"), 200)),
    ]);
    await settled();

    expect(resp).not.toBe("TIMEOUT");
    expect((resp as any)?.ok).toBe(false);

    // 桌面恢复后：新请求正常发出；被清掉的 status 不得复活补发
    const pendingSearch = h.dispatch({ cmd: "search", query: "y" });
    await settled();
    respondOnLastPort(h, { ok: true, data: [] });
    const resp2 = await pendingSearch;
    expect(resp2?.ok).toBe(true);
    expect(h.frames.map((f) => f?.cmd)).toEqual(["search"]);
  });

  it("appearance:断连时回内存缓存且不触发重连", async () => {
    const h = installSwChrome();
    await import("./service_worker.js");
    h.disconnectLastPort();
    const resp = await h.dispatch({ cmd: "appearance" });
    expect(resp).toEqual({ ok: true, data: { appearance: "light" } });
    await settled();
    expect(h.ports.length).toBe(1); // 无新连接:popup 永不被桥状态阻塞
  });

  it("appearance:成功响应刷新缓存,断连后回新值", async () => {
    const h = installSwChrome();
    await import("./service_worker.js");
    const p = h.dispatch({ cmd: "appearance" });
    await settled();
    respondOnLastPort(h, { ok: true, data: { appearance: "dark" } });
    expect(await p).toEqual({ ok: true, data: { appearance: "dark" } });
    h.disconnectLastPort();
    const resp = await h.dispatch({ cmd: "appearance" });
    expect(resp).toEqual({ ok: true, data: { appearance: "dark" } });
  });
});
