import { describe, it, expect } from "vitest";
import { normalizeHost, registrableDomain, matchTier, pickBestTier, pickRegistrableMatch } from "./domain.js";

describe("normalizeHost", () => {
  it("无 scheme 补全 https://", () => {
    expect(normalizeHost("github.com").host).toBe("github.com");
  });
  it("去 www. 前缀", () => {
    expect(normalizeHost("https://www.example.com/x").host).toBe("example.com");
  });
  it("主机名小写", () => {
    expect(normalizeHost("https://MAIL.GOOGLE.com/Inbox").host).toBe("mail.google.com");
  });
  it("默认端口被 URL 归一（host 无端口）", () => {
    expect(normalizeHost("https://example.com/").host).toBe("example.com");
  });
  it("非默认端口保留", () => {
    expect(normalizeHost("https://localhost:3000/").host).toBe("localhost:3000");
  });
  it("hostname 不含端口", () => {
    expect(normalizeHost("https://localhost:3000/").hostname).toBe("localhost");
  });
  it("非法 URL → 空串", () => {
    expect(normalizeHost("not a url").host).toBe("");
  });
});

describe("registrableDomain", () => {
  it("普通域名取末 2 段", () => {
    expect(registrableDomain("login.paypal.com")).toBe("paypal.com");
  });
  it("com.cn 多段后缀取末 3 段", () => {
    expect(registrableDomain("www.icbc.com.cn")).toBe("icbc.com.cn");
  });
  it("co.uk 多段后缀取末 3 段", () => {
    expect(registrableDomain("evil.co.uk")).toBe("evil.co.uk");
  });
  it("单段域名原样返回", () => {
    expect(registrableDomain("localhost")).toBe("localhost");
  });
  it("大小写不敏感", () => {
    expect(registrableDomain("LOGIN.PAYPAL.COM")).toBe("paypal.com");
  });
});

describe("matchTier 四层", () => {
  const page = "https://drive.google.com/f";
  it("tier1 全匹配：scheme+host+path 全等", () => {
    expect(matchTier("https://drive.google.com/f", page)).toBe(1);
  });
  it("异 scheme 同 host+path = tier2", () => {
    expect(matchTier("http://drive.google.com/f", page)).toBe(2);
  });
  it("同 host 异 path = tier3", () => {
    expect(matchTier("https://drive.google.com/other", page)).toBe(3);
    expect(matchTier("https://drive.google.com", page)).toBe(3);
  });
  it("www. 前缀等价（归一后同 host）", () => {
    expect(matchTier("https://www.drive.google.com/f", page)).toBe(1);
  });
  it("异子域同注册域 = tier4", () => {
    expect(matchTier("https://mail.google.com/inbox", page)).toBe(4);
  });
  it("真子域仍属同注册域 = tier4", () => {
    expect(matchTier("https://evil.google.com/f", page)).toBe(4);
  });
  it("异注册域 = 0（含子域托造）", () => {
    expect(matchTier("https://paypal.com/f", page)).toBe(0);
    expect(matchTier("https://paypai.com/f", page)).toBe(0);
    expect(matchTier("https://paypal.com.evil.com/f", page)).toBe(0); // 注册域=evil.com
  });
  it("query/hash 不参与比较", () => {
    expect(matchTier("https://drive.google.com/f?q=1#h", "https://drive.google.com/f?q=2#z")).toBe(1);
  });
  it("端口参与：localhost:3000 不匹配 localhost:8080（含 tier4）", () => {
    expect(matchTier("http://localhost:3000/a", "http://localhost:8080/a")).toBe(0);
  });
  it("端口参与：同端口同 host 异 path = tier3（对比上例，端口相同才能命中）", () => {
    expect(matchTier("http://localhost:3000/a", "http://localhost:3000/b")).toBe(3);
  });
  it("非法 URL = 0", () => {
    expect(matchTier("not a url", page)).toBe(0);
  });
  it("无 scheme 条目可匹配（补 https://）", () => {
    expect(matchTier("drive.google.com/f", page)).toBe(1);
  });
  it("托管后缀坍缩：github.io 子页视为同注册域（设计权衡，SECURITY.md 有记录）", () => {
    expect(registrableDomain("alice.github.io")).toBe("github.io");
    expect(matchTier("https://alice.github.io/x", "https://bob.github.io/y")).toBe(4);
  });
});

describe("pickBestTier / pickRegistrableMatch", () => {
  const page = "https://drive.google.com/f";
  it("多条目取最高层", () => {
    const entries = [
      { url: "https://drive.google.com/other" }, // tier3
      { url: "https://drive.google.com/f" }, // tier1
    ];
    expect(pickBestTier(entries, page)?.url).toBe("https://drive.google.com/f");
  });
  it("同层取数组序第一个", () => {
    const entries = [
      { url: "https://drive.google.com/a" },
      { url: "https://drive.google.com/b" },
    ];
    expect(pickBestTier(entries, page)?.url).toBe("https://drive.google.com/a");
  });
  it("仅 tier4 命中时 pickBestTier 返回 null", () => {
    const entries = [{ url: "https://mail.google.com/inbox" }];
    expect(pickBestTier(entries, page)).toBeNull();
  });
  it("pickRegistrableMatch 取跨子域候选", () => {
    const entries = [{ url: "https://mail.google.com/inbox" }];
    expect(pickRegistrableMatch(entries, page)?.url).toBe("https://mail.google.com/inbox");
  });
  it("pickRegistrableMatch 异注册域返回 null", () => {
    const entries = [{ url: "https://paypal.com/x" }];
    expect(pickRegistrableMatch(entries, page)).toBeNull();
  });
  it("tier2 胜过 tier3（数值小=更精确）", () => {
    const entries = [
      { url: "https://drive.google.com/other" }, // tier3
      { url: "http://drive.google.com/f" }, // tier2
    ];
    expect(pickBestTier(entries, page)?.url).toBe("http://drive.google.com/f");
  });
  it("空数组 → null", () => {
    expect(pickBestTier([], page)).toBeNull();
    expect(pickRegistrableMatch([], page)).toBeNull();
  });
});
