import { describe, expect, it } from "vitest";
import { MASCOT } from "$lib/pet/mascot-assets";

describe("mascot 固定素材（Vault Steel §11：分皮肤素材表已移除）", () => {
  it("单一形象指向本地 Fluent Emoji png", () => {
    expect(MASCOT.src).toMatch(/^\/mascots\/.+_3d\.png$/);
  });
  it("无 tint（原色呈现，深/亮主题共用）", () => {
    expect(MASCOT.tint).toBeUndefined();
  });
});
