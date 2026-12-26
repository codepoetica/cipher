import { describe, it, expect } from "vitest";
import { aggregateDomain, historyReuse } from "./domain";
import type { PasswordRecord } from "./types";

describe("aggregateDomain", () => {
  it("剥掉最外层子域", () => {
    expect(aggregateDomain("https://c.a.com/login")).toBe("a.com");
  });
  it("深层子域逐层剥", () => {
    expect(aggregateDomain("https://d.c.a.com")).toBe("c.a.com");
    expect(aggregateDomain("https://e.d.c.a.com")).toBe("d.c.a.com");
  });
  it("本就是一二级域名则保持不变", () => {
    expect(aggregateDomain("https://a.com")).toBe("a.com");
  });
  it("无协议裸域名也可解析", () => {
    expect(aggregateDomain("baidu.com")).toBe("baidu.com");
  });
  it("大小写归一化", () => {
    expect(aggregateDomain("https://WWW.BAIDU.COM")).toBe("baidu.com");
  });
  it("IPv4 原样返回", () => {
    expect(aggregateDomain("https://192.168.1.1:8080/admin")).toBe("192.168.1.1");
  });
  it("单段主机名原样返回", () => {
    expect(aggregateDomain("https://localhost:8080")).toBe("localhost");
  });
  it("非法 URL 返回空串", () => {
    expect(aggregateDomain("")).toBe("");
    expect(aggregateDomain("not a url")).toBe("");
  });
});


describe("historyReuse", () => {
  it("命中历史密码返回记录，未命中返回 undefined", () => {
    const history: PasswordRecord[] = [
      { password: "old-pass-1", changed_at: 1700000000 },
      { password: "old-pass-2", changed_at: 1700000100 },
    ];
    expect(historyReuse(history, "old-pass-2")).toBe(history[1]);
    expect(historyReuse(history, "brand-new-pass")).toBeUndefined();
    expect(historyReuse([], "x")).toBeUndefined();
  });
});
