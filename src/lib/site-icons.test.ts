import { describe, expect, it } from "vitest";
import { siteMonogram } from "./site-icons";

describe("siteMonogram（离线品牌字母简称，替代 emoji favicon）", () => {
  it("URL 域名命中返回 1–2 位大写拉丁简称", () => {
    expect(siteMonogram("我的账号", "https://github.com")).toBe("GH");
    expect(siteMonogram("", "https://www.slack.com")).toBe("S");
    expect(siteMonogram("", "https://gitlab.com")).toBe("GL");
  });

  it("子域名命中主域", () => {
    expect(siteMonogram("", "https://gist.github.com/me")).toBe("GH");
    expect(siteMonogram("", "https://accounts.google.com")).toBe("G");
  });

  it("英文标题命中简称，且全部输出为 1–2 位大写字母", () => {
    expect(siteMonogram("GitHub 工作", "")).toBe("GH");
    expect(siteMonogram("ChatGPT", "")).toBe("C");
    for (const t of ["GitHub", "Slack", "Docker", "Notion", "Netflix", "PayPal"]) {
      const m = siteMonogram(t, "");
      if (m !== null) expect(m).toMatch(/^[A-Z]{1,2}$/);
    }
  });

  it("中文站点或未命中站点返回 null（由调用方回退中文标题首字）", () => {
    expect(siteMonogram("微信", "")).toBeNull();
    expect(siteMonogram("招商银行信用卡", "")).toBeNull();
    expect(siteMonogram("测试条目", "https://example.com")).toBeNull();
    expect(siteMonogram("个人笔记", "")).toBeNull();
  });
});
