let port = null;
let reconnectTimer = null;
// appearance 最近一次解析值(spec 2026-09-12 §6.1):断连时回缓存,popup 永不被阻塞
let cachedAppearance = "light";
/** 断连后置位；重连并收到桌面端首个响应时广播 nm-reconnected 并复位 */
let wasDisconnected = false;
/** 连接恢复：通知所有内容脚本自动重试（页面无需刷新），不缓存任何待填凭据 */
function notifyReconnected() {
    chrome.tabs.query({}, (tabs) => {
        for (const t of tabs) {
            if (t.id === undefined)
                continue;
            // 无内容脚本的页面会 reject，静默忽略即可
            chrome.tabs.sendMessage(t.id, { cmd: "nm-reconnected" }).catch(() => { });
        }
    });
}
function connect() {
    if (reconnectTimer) {
        clearTimeout(reconnectTimer);
        reconnectTimer = null;
    }
    try {
        port = chrome.runtime.connectNative("com.cipher.nmhost");
        port.onMessage.addListener((msg) => {
            // 收到桌面端响应 = 连接真正恢复：广播一次（只广播首个响应，之后复位标记）
            if (wasDisconnected) {
                wasDisconnected = false;
                notifyReconnected();
            }
            // 只 resolve 最旧的 pending 请求（FIFO）
            const entry = pending.shift();
            if (entry)
                entry[1](msg);
        });
        port.onDisconnect.addListener(() => {
            port = null;
            wasDisconnected = true;
            // 桌面端未运行？清空 pending：逐个以失败结束（含可能排队的 save，绝不跨断连存活）
            clearPending(new Error("Error: Native Messaging 断开"));
            // 10 秒后重连
            if (reconnectTimer)
                clearTimeout(reconnectTimer);
            reconnectTimer = setTimeout(connect, 10000);
        });
        // 连接就绪：补发连接窗口内排队的请求，避免断线/冷启动后第一次请求被丢。
        // （save 永远不会出现在这里：它只允许在端口已存活时入队直发）
        for (const entry of pending) {
            port.postMessage(entry[0]);
        }
    }
    catch (e) {
        console.error("Native Messaging 连接失败:", e);
        wasDisconnected = true;
        // 建连失败即拒绝全部排队请求（fail-closed）：宁可让用户立刻看到失败，
        // 也不让请求带着凭据悬挂等待下次重试成功后被延迟执行。
        clearPending(new Error("Error: Native Messaging 断开"));
        if (reconnectTimer)
            clearTimeout(reconnectTimer);
        reconnectTimer = setTimeout(connect, 10000);
    }
}
let pending = [];
/** 清空排队请求：逐个以失败结束。save 明文随队列一起丢弃，不跨断连存活。 */
function clearPending(err) {
    pending.forEach((entry) => entry[2](err));
    pending = [];
}
function sendMessage(req) {
    return new Promise((resolve, reject) => {
        // fail-closed 红线：save 携带明文密码，绝不在断连窗口排队缓存、绝不自动补发；
        // 只允许端口已存活时直发（响应仍按 FIFO 配对）。
        if (req.cmd === "save" && !port) {
            reject(new Error("Error: Native Messaging 断开"));
            return;
        }
        const entry = [req, resolve, reject];
        pending.push(entry);
        if (port) {
            try {
                port.postMessage(req);
            }
            catch {
                // 端口在检查与发送之间刚好死亡：摘除本条并立即失败，不留悬挂项
                pending.splice(pending.indexOf(entry), 1);
                reject(new Error("Error: Native Messaging 断开"));
            }
        }
        else {
            // 无端口（非 save 的断线重连/冷启动窗口）：带队建连。
            // connect 内部把「建连失败」也视为 fail-closed —— clearPending 当场拒绝包括本条在内的全部排队项，
            // 而不是让请求带着凭据悬挂等待重试成功后被延迟执行。
            connect();
        }
    });
}
// 处理来自 content_script / popup 的消息
chrome.runtime.onMessage.addListener((req, sender, sendResponse) => {
    // F27：只接受扩展自身（popup / content script）消息。网页在隔离世界无法直接调用
    // chrome.runtime.sendMessage（无 externally_connectable），此检查属纵深防御。
    if (sender.id !== chrome.runtime.id) {
        sendResponse({ ok: false, error: "forbidden" });
        return false;
    }
    // 连接策略统一收敛在 sendMessage：何时直发、何时排队、save 为何当场失败，都由它裁决，
    // 监听器自身不预建连（否则同步建连异常发生在请求入队之前，无法兑现「即清即拒」）。
    // appearance 查询(spec 2026-09-12 §6.1):断连回内存缓存;与 save 不同,
    // appearance 无明文、可安全兜底,不占用 pending 队列
    if (req.cmd === "appearance") {
        if (!port) {
            sendResponse({ ok: true, data: { appearance: cachedAppearance } });
            return false;
        }
        sendMessage(req)
            .then((resp) => {
            const a = resp?.data?.appearance;
            if (resp.ok && (a === "light" || a === "dark"))
                cachedAppearance = a;
            sendResponse(resp);
        })
            .catch(() => sendResponse({ ok: true, data: { appearance: cachedAppearance } }));
        return true;
    }
    sendMessage(req)
        .then(sendResponse)
        .catch((e) => {
        sendResponse({ ok: false, error: String(e) });
    });
    return true; // 异步响应
});
// 内容脚本持有的长连接：让 service worker 在含密码框的页面打开期间不因空闲被终止，
// 原生消息 port 因此常驻，点击 🔑 时无需冷启动 Native Messaging（省掉数百 ms 延迟）
const keepalivePorts = new Set();
chrome.runtime.onConnect.addListener((port) => {
    if (port.name === "keepalive") {
        keepalivePorts.add(port);
        port.onDisconnect.addListener(() => {
            // 消费 bfcache 关闭端口时置位的 lastError，避免 "Unchecked runtime.lastError"
            chrome.runtime.lastError;
            keepalivePorts.delete(port);
        });
    }
});
// 扩展安装/启动时连接
connect();
export {};
