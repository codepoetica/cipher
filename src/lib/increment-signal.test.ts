import { describe, expect, it } from "vitest";
import { createIncrementSignalGate } from "./increment-signal";

describe("createIncrementSignalGate", () => {
  it("treats a nonzero mount-time value as already handled", () => {
    const consume = createIncrementSignalGate(4);
    expect(consume(4)).toBe(false);
  });

  it("returns true once for each increase, including jumps", () => {
    const consume = createIncrementSignalGate(4);
    expect(consume(5)).toBe(true);
    expect(consume(5)).toBe(false);
    expect(consume(7)).toBe(true);
    expect(consume(7)).toBe(false);
  });

  it("keeps health and generator consumers independent", () => {
    const health = createIncrementSignalGate(2);
    const generator = createIncrementSignalGate(8);
    expect(health(3)).toBe(true);
    expect(generator(8)).toBe(false);
    expect(generator(9)).toBe(true);
    expect(health(3)).toBe(false);
  });
});
