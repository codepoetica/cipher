/** 空闲小动作定义 */
export interface IdleAction {
  class: string;
  label: string;
  durationMs: number;
}

export const IDLE_ACTIONS: IdleAction[] = [
  { class: "anim-blink",  label: "blink",  durationMs: 400 },
  { class: "anim-look",   label: "look",   durationMs: 1500 },
  { class: "anim-tail",   label: "tail",   durationMs: 1200 },
  { class: "anim-yawn",   label: "yawn",   durationMs: 2000 },
  { class: "anim-stretch",label: "stretch", durationMs: 2200 },
];

/** 关键时刻信号定义 */
export interface SignalEvent {
  type: "weak_detected" | "pwned_detected" | "expiry";
  bubbleText: string;
}

export interface BehaviorState {
  idleAction: string | null;   // 当前小动作的 CSS class
  signalBubble: string | null; // 当前气泡文案
  signalUntil: number;         // 气泡到期时间戳
}

/** 节流记录：每类信号每天至多 1 次 */
let signalLog: Record<string, string> = {}; // { signalType: "2026-08-21" }

export function resetSignalLog() { signalLog = {}; }

export function canSignal(type: string, today: string): boolean {
  return signalLog[type] !== today;
}

export function markSignal(type: string, today: string) {
  signalLog[type] = today;
}

/** 生成空闲动作（返回 CSS class 或 null） */
export function pickIdleAction(prevAction: string | null, now: number, lastActionAt: number, enabled: boolean): string | null {
  if (!enabled) return null;
  const elapsed = now - lastActionAt;
  // 间隔 20-90s
  if (elapsed < 20000) return null;
  if (prevAction && elapsed < 3000) return null; // 当前动作未播完
  const idx = Math.floor((now / 1000) % IDLE_ACTIONS.length);
  const action = IDLE_ACTIONS[idx];
  // 跳过之前的动作避免重复
  if (action.class === prevAction) return IDLE_ACTIONS[(idx + 1) % IDLE_ACTIONS.length].class;
  return action.class;
}
