import { readFileSync } from "node:fs";
import { describe, it, expect } from "vitest";

const css = readFileSync(new URL("../app.css", import.meta.url), "utf8");

const MOODS = ["idle", "happy", "worried", "sad", "sleepy", "celebrate"] as const;
const NON_IDLE = ["happy", "worried", "sad", "sleepy", "celebrate"] as const;
const BUBBLE_GLYPH: Record<string, string> = {
  happy: "♥", worried: "💦", sad: "💧", sleepy: "💤", celebrate: "✨",
};

describe("mascot mood contract", () => {
  it("defines all 6 moods the engine will drive", () => {
    for (const m of MOODS) {
      expect(css).toContain(`.mascot-layer[data-mood="${m}"]`);
    }
  });
  it("hides the mood bubble by default and shows it only in non-idle moods", () => {
    expect(css).toMatch(/\.mascot-layer \.mood-bubble\s*\{[^}]*opacity:\s*0/);
    for (const m of NON_IDLE) {
      // [^{]* 允许多个非 idle 气泡选择器逗号合并进同一规则块
      expect(css).toMatch(
        new RegExp(`\\.mascot-layer\\[data-mood="${m}"\\] \\.mood-bubble[^{]*\\{[^}]*opacity:\\s*1`)
      );
    }
  });
  it("maps every non-idle mood to a bubble glyph", () => {
    for (const [mood, glyph] of Object.entries(BUBBLE_GLYPH)) {
      expect(css).toContain(`.mascot-layer[data-mood="${mood}"] .mood-bubble::after`);
      expect(css).toContain(`content: "${glyph}"`);
    }
  });
  it("applies whole-mascot mood postures (bob / tilt / slow)", () => {
    expect(css).toMatch(/@keyframes mascot-bob/);
    expect(css).toMatch(/\.mascot-layer\[data-mood="happy"\] \.mascot/);
    expect(css).toMatch(/\.mascot-layer\[data-mood="worried"\] \.mascot/);
    expect(css).toMatch(/\.mascot-layer\[data-mood="sleepy"\] \.mascot/);
    expect(css).toMatch(/\.mascot-layer\[data-mood="celebrate"\] \.mascot/);
  });
});
