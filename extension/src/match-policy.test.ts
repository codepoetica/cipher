import { describe, it, expect } from "vitest";
import { classifyMatch, chooseFill, canFill, planSaveAction, rankCandidates } from "./match-policy.js";

/** 构造候选条目(与扩展 search 返回的安全元数据同形;favorite/last_used_at 仅在显式给出时携带) */
function entry(over: Partial<{ id: string; title: string; username: string; url: string; category: string; favorite: boolean; last_used_at: number }> = {}) {
  return {
    id: over.id ?? "e1",
    title: over.title ?? "条目",
    username: over.username ?? "alice",
    url: over.url ?? "https://github.com/login",
    category: over.category ?? "工作",
    ...(over.favorite !== undefined ? { favorite: over.favorite } : {}),
    ...(over.last_used_at !== undefined ? { last_used_at: over.last_used_at } : {}),
  };
}

describe("classifyMatch", () => {
  const page = "https://github.com/login";
  it("tier1 全匹配 → exact", () => {
    expect(classifyMatch("https://github.com/login", page)).toBe("exact");
  });
  it("tier2 异 scheme 同 host+path → exact", () => {
    expect(classifyMatch("http://github.com/login", page)).toBe("exact");
  });
  it("tier3 同 host 异 path → exact", () => {
    expect(classifyMatch("https://github.com/settings", page)).toBe("exact");
  });
  it("www. 前缀等价 → exact", () => {
    expect(classifyMatch("https://www.github.com/login", page)).toBe("exact");
  });
  it("tier4 跨子域同注册域 → registrable", () => {
    expect(classifyMatch("https://mail.google.com/inbox", "https://drive.google.com/f")).toBe("registrable");
  });
  it("异注册域 → reject", () => {
    expect(classifyMatch("https://paypal.com/login", page)).toBe("reject");
  });
  it("子域托造（paypal.com.evil.com）→ reject", () => {
    expect(classifyMatch("https://paypal.com.evil.com/login", page)).toBe("reject");
  });
  it("非法 URL → reject", () => {
    expect(classifyMatch("not a url", page)).toBe("reject");
    expect(classifyMatch("", page)).toBe("reject");
  });
});

describe("rankCandidates(spec 2026-09-02 §1)", () => {
  it("同级内:星标 > 顶级域名条目 > 最近使用 > 从未使用 > 数组序", () => {
    // 全部 registrable 才能只测同级规则:页面 drive.google.com
    const pg = "https://drive.google.com/f";
    const d = chooseFill([
      entry({ id: "plain", url: "https://mail.google.com/a", last_used_at: 500 }), // 子域,最近使用
      entry({ id: "fav", url: "https://docs.google.com/b", favorite: true }),      // 星标子域
      entry({ id: "root", url: "https://google.com", last_used_at: 5 }),           // 顶级域名条目
      entry({ id: "old", url: "https://calendar.google.com/c" }),                  // 从未使用(缺省 0)
    ], pg);
    expect(d.kind).toBe("fill");
    if (d.kind === "fill") expect(d.candidates.map((c) => c.id)).toEqual(["fav", "root", "plain", "old"]);
  });

  it("匹配等级恒第一:registrable 即使星标+最近使用也排在 exact 后", () => {
    const d = chooseFill([
      entry({ id: "r", url: "https://gist.github.com/x", favorite: true, last_used_at: 99 }),
      entry({ id: "e", url: "https://github.com/login" }),
    ], "https://github.com/login");
    expect(d.kind).toBe("fill");
    if (d.kind === "fill") expect(d.candidates.map((c) => c.id)).toEqual(["e", "r"]);
  });

  it("缺失 favorite/last_used_at 按 false/0 兜底(旧桌面端兼容)", () => {
    const d = chooseFill([{ id: "legacy", title: "t", username: "u", url: "https://github.com/login", category: "工作" }], "https://github.com/login");
    expect(d.kind).toBe("fill");
    if (d.kind === "fill") {
      expect(d.best.favorite).toBe(false);
      expect(d.best.lastUsedAt).toBe(0);
    }
  });

  it("全同级全同时保持数组序(稳定)", () => {
    const d = chooseFill([
      entry({ id: "a", url: "https://gist.github.com/1" }),
      entry({ id: "b", url: "https://gist.github.com/2" }),
    ], "https://github.com/login");
    expect(d.kind).toBe("fill");
    if (d.kind === "fill") expect(d.candidates.map((c) => c.id)).toEqual(["a", "b"]);
  });
});

describe("chooseFill", () => {
  const page = "https://github.com/login";

  it("唯一 exact 候选 → fill,best 即该条", () => {
    const d = chooseFill([entry({ url: "https://github.com/login" })], page);
    expect(d.kind).toBe("fill");
    if (d.kind === "fill") {
      expect(d.best.url).toBe("https://github.com/login");
      expect(d.best.match).toBe("exact");
      expect(d.candidates).toHaveLength(1);
    }
  });

  it("多个 exact → fill(不再强制选择),best 按优先级,candidates 全量随行", () => {
    const d = chooseFill([
      entry({ id: "a", username: "alice", url: "https://github.com/login" }),
      entry({ id: "b", username: "bob", url: "https://github.com/session", favorite: true }),
    ], page);
    expect(d.kind).toBe("fill");
    if (d.kind === "fill") {
      expect(d.best.id).toBe("b");
      expect(d.candidates.map((c) => c.id)).toEqual(["b", "a"]);
    }
  });

  it("仅 registrable(含单个)→ fill(spec 核心变化:不再弹面板)", () => {
    const d = chooseFill([entry({ url: "https://gist.github.com/x" })], page);
    expect(d.kind).toBe("fill");
    if (d.kind === "fill") {
      expect(d.best.id).toBe("e1");
      expect(d.candidates[0].match).toBe("registrable");
    }
  });

  it("无任何匹配 → reject", () => {
    expect(chooseFill([entry({ url: "https://paypal.com/login" })], page).kind).toBe("reject");
  });

  it("空候选 → reject", () => {
    expect(chooseFill([], page).kind).toBe("reject");
  });

  it("非法页面 URL → reject(fail-closed)", () => {
    expect(chooseFill([entry({ url: "https://github.com/login" })], "").kind).toBe("reject");
    expect(chooseFill([entry({ url: "https://github.com/login" })], "not a url").kind).toBe("reject");
  });

  it("fill 候选只含安全元数据:id/title/username/url/category/favorite/lastUsedAt/match", () => {
    const fat = {
      ...entry({ id: "x", url: "https://github.com/other" }),
      password: "p@ss",
      notes: "机密备注",
      totp_secret: "JBSWY3DPEHPK3PXP",
      password_history: ["old"],
    };
    const d = chooseFill([fat], page);
    expect(d.kind).toBe("fill");
    if (d.kind === "fill") {
      expect(Object.keys(d.best).sort()).toEqual(["category", "favorite", "id", "lastUsedAt", "match", "title", "url", "username"]);
    }
  });
});

describe("canFill", () => {
  const page = "https://github.com/login";
  it("fill 可填充", () => {
    expect(canFill(chooseFill([entry({ url: "https://github.com/login" })], page))).toBe(true);
  });
  it("reject 永不可填充", () => {
    expect(canFill(chooseFill([entry({ url: "https://paypal.com/x" })], page))).toBe(false);
    expect(canFill(chooseFill([], page))).toBe(false);
  });
});

describe("planSaveAction", () => {
  it("同 host + 同 username → 更新该条目", () => {
    const e = entry({ id: "e1", username: "alice", url: "https://github.com/login" });
    const plan = planSaveAction([e], "https://github.com", "alice");
    expect(plan.kind).toBe("update");
    if (plan.kind === "update") expect(plan.entry.id).toBe("e1");
  });

  it("host 归一化后相同仍算同站点（www/端口/大小写/路径）", () => {
    const e = entry({ id: "e1", username: "alice", url: "https://www.Example.com/login" });
    expect(planSaveAction([e], "http://example.com:8443/x", "alice").kind).toBe("update");
  });

  it("同 host 不同 username → 新建", () => {
    const e = entry({ id: "e1", username: "alice", url: "https://github.com/login" });
    expect(planSaveAction([e], "https://github.com", "bob").kind).toBe("new");
  });

  it("不同 host 同 username → 新建", () => {
    const e = entry({ id: "e1", username: "alice", url: "https://gitlab.com/login" });
    expect(planSaveAction([e], "https://github.com", "alice").kind).toBe("new");
  });

  it("候选为空 → 新建", () => {
    expect(planSaveAction([], "https://github.com", "alice").kind).toBe("new");
  });

  it("多条同 host+username 命中时取第一条（桌面端为最终裁决者）", () => {
    const a = entry({ id: "a", username: "alice", url: "https://github.com/1" });
    const b = entry({ id: "b", username: "alice", url: "https://github.com/2" });
    const plan = planSaveAction([a, b], "https://github.com", "alice");
    expect(plan.kind).toBe("update");
    if (plan.kind === "update") expect(plan.entry.id).toBe("a");
  });

  it("host 不可解析 → fail-closed 新建（不得误更新其它站点条目）", () => {
    const e = entry({ id: "e1", username: "alice", url: "https://github.com/login" });
    expect(planSaveAction([e], "not a url", "alice").kind).toBe("new");
  });
});
