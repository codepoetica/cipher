// CDP 探针：测 IPC 基础命令 + 捕获解锁时的运行时异常
// 用法：node cdp_probe.mjs  （脚本保持 45s 监听，期间请用户点解锁）
const WS = "ws://localhost:9222/devtools/page/F0CE2A25EA51068D1DB098BCE570D86D";

const ws = new WebSocket(WS);
let id = 0;
const pending = new Map();
const events = [];

function send(method, params = {}) {
  return new Promise((resolve, reject) => {
    const mid = ++id;
    pending.set(mid, { resolve, reject });
    ws.send(JSON.stringify({ id: mid, method, params }));
  });
}

ws.onmessage = (ev) => {
  const msg = JSON.parse(ev.data);
  if (msg.id && pending.has(msg.id)) {
    const { resolve, reject } = pending.get(msg.id);
    pending.delete(msg.id);
    if (msg.error) reject(new Error(JSON.stringify(msg.error)));
    else resolve(msg.result);
  } else if (msg.method) {
    events.push(msg);
  }
};

/** 带超时的 Runtime.evaluate（awaitPromise 处理 invoke Promise） */
async function evalJs(expr, timeoutMs = 6000) {
  const r = await send("Runtime.evaluate", {
    expression: `(async()=>{try{return {ok:true, v: await Promise.race([${expr}, new Promise((_,rej)=>setTimeout(()=>rej(new Error('TIMEOUT')),${timeoutMs}))])}}catch(e){return {ok:false, v: String(e)}}})()`,
    awaitPromise: true,
    returnByValue: true,
  });
  return r.result.value;
}

ws.onopen = async () => {
  try {
    console.log("=== CDP connected ===");
    await send("Runtime.enable");
    await send("Log.enable");

    // 1. __TAURI_INTERNALS__ 是否存在
    const tauri = await evalJs(`typeof window.__TAURI_INTERNALS__`);
    console.log("[internals]", JSON.stringify(tauri));

    // 2. 页面当前状态（按钮文字/模式）
    const ui = await evalJs(`document.querySelector('.unlock button[type=submit], .unlock .btn-primary, form button')?.textContent ?? document.body.innerText.slice(0,80)`);
    console.log("[ui]", JSON.stringify(ui));

    // 3. 无副作用命令测试（IPC 通不通）
    for (const name of ["has_vault", "unlock_status", "get_settings"]) {
      const r = await evalJs(`window.__TAURI_INTERNALS__.invoke('${name}')`, 5000);
      console.log(`[invoke:${name}]`, JSON.stringify(r));
    }

    // 4. 监听阶段：等用户点解锁，捕获异常（45 秒）
    console.log("=== 监听 45s：请现在去窗口里点解锁 ===");
    const t0 = Date.now();
    while (Date.now() - t0 < 45000) {
      await new Promise((r) => setTimeout(r, 300));
      for (const ev of events.splice(0)) {
        if (ev.method === "Runtime.exceptionThrown") {
          const d = ev.params.exceptionDetails;
          console.log("[EXCEPTION]", JSON.stringify({
            text: d.text,
            exception: d.exception?.description ?? "",
            stack: d.stackTrace?.callFrames?.slice(0,6).map((f) => `${f.url}:${f.lineNumber}:${f.columnNumber} ${f.functionName ?? ""}`),
          }));
        } else if (ev.method === "Runtime.consoleAPICalled") {
          console.log("[console]", ev.params.type, JSON.stringify(ev.params.args.map((a) => a.value ?? a.description ?? "")));
        } else if (ev.method === "Log.entryAdded") {
          console.log("[log]", JSON.stringify(ev.params.entry));
        }
      }
    }
    console.log("=== 监听结束 ===");
  } catch (e) {
    console.error("ERR", e.message);
  } finally {
    ws.close();
    process.exit(0);
  }
};
ws.onerror = (e) => console.error("WS ERROR", e.message);
