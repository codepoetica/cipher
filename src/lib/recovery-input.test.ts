import { describe, expect, it } from "vitest";
import {
  invalidRecoveryChars,
  normalizeRecoveryCode,
  RECOVERY_ALPHABET,
  groupRecoveryCode,
} from "./recovery-input";

describe("normalizeRecoveryCode", () => {
  it("去空白/连字符并转大写", () => {
    expect(normalizeRecoveryCode("abcd-efgh jklm-npqr")).toBe("ABCDEFGHJKLMNPQR");
  });
  it("剔除字母表外字符（含易混 I/O/0/1）", () => {
    expect(normalizeRecoveryCode("I0O1-ABCD")).toBe("ABCD");
  });
  it("空串不变", () => {
    expect(normalizeRecoveryCode("")).toBe("");
  });
});

describe("groupRecoveryCode", () => {
  it("按 4 位分组", () => {
    expect(groupRecoveryCode("ABCDEFGH")).toBe("ABCD EFGH");
  });
  it("空串为空", () => {
    expect(groupRecoveryCode("")).toBe("");
  });
});

describe("invalidRecoveryChars", () => {
  it("报告字母表外字符（去重）", () => {
    expect(invalidRecoveryChars("AB0CDO1EF").sort()).toEqual(["0", "1", "O"].sort());
  });
  it("空白/连字符不计为非法", () => {
    expect(invalidRecoveryChars("AB-CD EF")).toEqual([]);
  });
  it("合法字符无非法", () => {
    expect(invalidRecoveryChars(RECOVERY_ALPHABET)).toEqual([]);
  });
});
