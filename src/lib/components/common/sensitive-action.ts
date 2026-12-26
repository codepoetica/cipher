/**
 * 敏感操作统一执行器 + 主密码回退确认装配（Task 3）。
 *
 * 后端敏感门生物验证失败（不可用/取消/失败——2026-08-27 裁决不分类）时，
 * 错误以稳定前缀 `[biometric] ` 返回（src-tauri/src/commands/gate.rs 的
 * BIOMETRIC_ERROR_PREFIX）。本模块据此重试且仅重试一次：
 *   1. 直接执行原动作；
 *   2. 命中 `[biometric]` 错误 → 弹 SensitiveActionConfirm 收集主密码；
 *   3. 调 request_sensitive_fallback 换取绑定该动作的一次性不透明令牌（60 秒内有效）；
 *   4. 携令牌重试原动作一次；取消 / 签发失败 / 重试失败都直接收场，绝不二次确认、绝不循环。
 *
 * 密码与令牌只经参数流转到对应 IPC，绝不写日志 / DOM 展示文本 / 分析事件。
 */
import { mount, unmount } from "svelte";
import { api } from "$lib/api";
import SensitiveActionConfirm from "./SensitiveActionConfirm.svelte";

/** 与 src-tauri/src/commands/gate.rs 的 BIOMETRIC_ERROR_PREFIX 逐字一致的镜像，勿单独改动 */
export const BIOMETRIC_ERROR_PREFIX = "[biometric] ";

/** 判定后端错误是否为生物门拒绝：仅认开头稳定前缀，不分子类型 */
export function isBiometricError(err: unknown): boolean {
  return typeof err === "string" && err.startsWith(BIOMETRIC_ERROR_PREFIX);
}

/** 展示层用：剥掉内部前缀后返回；非字符串照常 String() 化，不缓存任何明文 */
export function gateErrorMessage(err: unknown): string {
  const s = typeof err === "string" ? err : String(err);
  return s.startsWith(BIOMETRIC_ERROR_PREFIX) ? s.slice(BIOMETRIC_ERROR_PREFIX.length) : s;
}

/**
 * 敏感动作名登记表——与 src-tauri/src/commands/gate.rs 的 GATES 镜像。
 * 仅收录前端会主动发起的动作；extension_get 由扩展通道后端自管，
 * delete_vault 尚无对应命令。新增敏感命令时两侧同步登记。
 */
export const GateActions = {
  copyPassword: "copy_password",
  revealPassword: "reveal_password",
  entryHistory: "entry_history",
  exportPlaintext: "export_plaintext",
  getEntry: "get_entry",
  settingsSecurity: "settings_security",
  settingsClipboard: "settings_clipboard",
  revealCustomField: "reveal_custom_field",
  copyCustomField: "copy_custom_field",
  changeMasterPassword: "change_master_password",
  /** SSH/GPG 私钥导出落盘（密钥柜 2026-08-28） */
  exportKeySecret: "export_key_secret",
  /** SSH/GPG 密钥材料移除（Task 2）：与导出同级敏感，独立登记保证确认文案与动作一致 */
  removeKey: "key_remove",
} as const;

/** 回退确认器：resolve(token)=已授权继续重试；null=用户取消 */
export type FallbackConfirmer = (action: string) => Promise<string | null>;

/** 回退确认框未决计数：框开着时 >0（2026-12-27 规格 §③）。
 *  供列表层忽略底层卡片点击——验证未决时不产生「取消被无视」的穿透感。
 *  正常同时最多 1 个框；计数而非布尔，防未来并发场景漏减。 */
let pendingGates = 0;

/** 是否存在未决的主密码回退确认框 */
export function isGatePending(): boolean {
  return pendingGates > 0;
}

/**
 * 弹出主密码回退确认框：动态挂载 SensitiveActionConfirm 到 body。
 * 结算（授权或取消）即卸载并清理宿主节点，输入随组件卸载清空。
 */
export const openFallbackConfirm: FallbackConfirmer = (action) =>
  new Promise((resolve) => {
    if (typeof document === "undefined") {
      resolve(null); // 无 DOM 环境（理论不到达）：按取消处理
      return;
    }
    pendingGates++;
    const host = document.createElement("div");
    document.body.appendChild(host);
    let settled = false;
    let app: Record<string, unknown> | null = null;
    const finish = (token: string | null) => {
      if (settled) return;
      settled = true;
      if (app) void unmount(app as Parameters<typeof unmount>[0]);
      host.remove();
      pendingGates--;
      resolve(token);
    };
    try {
      app = mount(SensitiveActionConfirm, {
        target: host,
        props: {
          action,
          onAuthorized: (token: string) => finish(token),
          onCancel: () => finish(null),
        },
      }) as unknown as Record<string, unknown>;
    } catch (err) {
      // mount 同步失败时不留下未决计数，否则卡片点击永久失效
      host.remove();
      pendingGates--;
      throw err;
    }
  });

/**
 * 受保护动作统一执行入口：把「后端强制验证 + 生物失败回退」收敛在调用方之外。
 * `requestFallback` 为测试注入点；生产使用默认的弹窗装配。
 */
export async function runProtectedAction<T>(
  action: string,
  run: (fallbackToken?: string | null) => Promise<T>,
  requestFallback: FallbackConfirmer = openFallbackConfirm,
): Promise<T> {
  try {
    return await run(null);
  } catch (err) {
    if (!isBiometricError(err)) throw err;
    // 签发失败（如主密码错误）与用户取消都不再触发第二次确认：
    let token: string | null;
    try {
      token = await requestFallback(action);
    } catch (issueErr) {
      throw issueErr; // 上抛签发错误，零重试
    }
    if (!token) throw err; // 取消：沿用原始生物错误语义，零重试
    // 仅此一次重试；其成败直接上抛——绝不再次进入确认
    return await run(token);
  }
}
