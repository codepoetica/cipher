import { describe, it, expect, beforeEach } from "vitest";
import { pickIdleAction, canSignal, markSignal, resetSignalLog, IDLE_ACTIONS } from "./behavior-scheduler";

describe("IDLE_ACTIONS", () => {
  it("has 5 actions", () => {
    expect(IDLE_ACTIONS.length).toBe(5);
  });

  it("each action has class, label, durationMs", () => {
    for (const a of IDLE_ACTIONS) {
      expect(a.class).toBeTruthy();
      expect(a.label).toBeTruthy();
      expect(a.durationMs).toBeGreaterThan(0);
    }
  });
});

describe("pickIdleAction", () => {
  const now = 1000000;

  it("returns null when disabled", () => {
    expect(pickIdleAction(null, now, now - 5000, false)).toBeNull();
  });

  it("returns null within 20s of last action", () => {
    expect(pickIdleAction(null, now, now - 15000, true)).toBeNull();
  });

  it("returns an action after 20s", () => {
    const r = pickIdleAction(null, now, now - 25000, true);
    expect(r).toBeTruthy();
    expect(typeof r).toBe("string");
  });

  it("does not return the same action as previous", () => {
    const r = pickIdleAction("anim-blink", now, now - 30000, true);
    expect(r).not.toBe("anim-blink");
  });
});

describe("signal throttling", () => {
  beforeEach(() => resetSignalLog());

  it("allows first signal of the day", () => {
    expect(canSignal("weak_detected", "2026-08-21")).toBe(true);
  });

  it("blocks second signal same type same day", () => {
    markSignal("weak_detected", "2026-08-21");
    expect(canSignal("weak_detected", "2026-08-21")).toBe(false);
  });

  it("allows signal on different day", () => {
    markSignal("weak_detected", "2026-08-21");
    expect(canSignal("weak_detected", "2026-08-22")).toBe(true);
  });
});
