// @vitest-environment jsdom
import { describe, expect, it, vi } from "vitest";
import {
  BIOMETRIC_ERROR_PREFIX,
  GateActions,
  gateErrorMessage,
  isBiometricError,
  isGatePending,
  runProtectedAction,
} from "./sensitive-action";

describe("isBiometricError：生物门错误判定（仅稳定前缀，不分子类型）", () => {
  it("带前缀的错误字符串返回 true", () => {
    expect(isBiometricError(`${BIOMETRIC_ERROR_PREFIX}身份验证未通过`)).toBe(true);
    expect(isBiometricError(BIOMETRIC_ERROR_PREFIX)).toBe(true);
  });

  it("其余任何值一律 false（普通错误/空串/非字符串/前缀不在开头）", () => {
    expect(isBiometricError("身份验证未通过")).toBe(false);
    expect(isBiometricError("回退授权无效或已过期")).toBe(false);
    expect(isBiometricError(`前缀不该出现在中间 ${BIOMETRIC_ERROR_PREFIX}`)).toBe(false);
    expect(isBiometricError("")).toBe(false);
    expect(isBiometricError(null)).toBe(false);
    expect(isBiometricError(undefined)).toBe(false);
    expect(isBiometricError(new Error("x"))).toBe(false);
    expect(isBiometricError({ error: BIOMETRIC_ERROR_PREFIX })).toBe(false);
  });
});

describe("gateErrorMessage：展示层剥离内部标记", () => {
  it("只剥一次前缀，其余错误原样透传", () => {
    expect(gateErrorMessage(`${BIOMETRIC_ERROR_PREFIX}身份验证未通过`)).toBe("身份验证未通过");
    expect(gateErrorMessage("尝试次数过多，请 30 秒后再试")).toBe("尝试次数过多，请 30 秒后再试");
    expect(gateErrorMessage(42)).toBe("42");
  });
});

describe("GateActions：动作名登记表与后端 GATES 镜像一致", () => {
  it("动作名非空且互不相同", () => {
    const values = Object.values(GateActions);
    for (const v of values) expect(v.length).toBeGreaterThan(0);
    expect(new Set(values).size).toBe(values.length);
  });

  it("包含本次接线的全部受保护动作", () => {
    for (const key of [
      "copyPassword", "revealPassword", "revealCustomField", "copyCustomField",
      "getEntry", "entryHistory", "exportPlaintext",
      "settingsSecurity", "settingsClipboard", "changeMasterPassword",
    ] as const) {
      expect(GateActions[key]).toBeTruthy();
    }
  });
});

describe("runProtectedAction：受保护调用方的回退重试接线", () => {
  const BIO_ERR = `${BIOMETRIC_ERROR_PREFIX}身份验证未通过`;

  function okRun(result = "done") {
    return vi.fn(async (_token?: string | null) => result);
  }

  it("首次即成功：不弹确认、不签发令牌、首次调用不带令牌", async () => {
    const run = okRun("ok");
    const confirm = vi.fn();
    const out = await runProtectedAction(GateActions.copyPassword, run, confirm);
    expect(out).toBe("ok");
    expect(run).toHaveBeenCalledTimes(1);
    expect(run).toHaveBeenCalledWith(null);
    expect(confirm).not.toHaveBeenCalled();
  });

  it("非生物错误直接上抛，不走回退流程", async () => {
    const run = vi.fn(async () => { throw "保险库未锁定"; });
    const confirm = vi.fn().mockResolvedValue("tok");
    await expect(runProtectedAction(GateActions.getEntry, run, confirm)).rejects.toBe("保险库未锁定");
    expect(run).toHaveBeenCalledTimes(1);
    expect(confirm).not.toHaveBeenCalled();
  });

  it("生物错误：确认换得一次性令牌后仅重试一次，令牌只交给该次重试", async () => {
    const calls: Array<string | null> = [];
    const run = vi.fn(async (token?: string | null) => {
      calls.push(token ?? null);
      if (calls.length === 1) throw BIO_ERR;
      return "retried-ok";
    });
    const confirm = vi.fn().mockResolvedValueOnce("opaque-tok-1");

    const out = await runProtectedAction(GateActions.revealPassword, run, confirm);

    expect(out).toBe("retried-ok");
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(confirm).toHaveBeenCalledWith(GateActions.revealPassword);
    expect(calls).toEqual([null, "opaque-tok-1"]); // 首次无令牌；重试恰好一次且携带该令牌
  });

  it("用户取消确认：沿用原始生物错误语义，零重试", async () => {
    const run = okRunButThrows(BIO_ERR);
    const confirm = vi.fn().mockResolvedValue(null);
    await expect(runProtectedAction(GateActions.copyCustomField, run, confirm)).rejects.toBe(BIO_ERR);
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("主密码签发失败：上抛签发错误，不再触发第二次确认与重试", async () => {
    const run = okRunButThrows(BIO_ERR);
    const confirm = vi.fn().mockRejectedValue("主密码不正确");
    await expect(runProtectedAction(GateActions.entryHistory, run, confirm)).rejects.toBe("主密码不正确");
    expect(confirm).toHaveBeenCalledTimes(1);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("重试仍失败：该次错误原样上抛，绝不进入二次确认循环", async () => {
    const run = okRunButThrows(BIO_ERR);
    const confirm = vi.fn().mockResolvedValue("tok");
    await expect(runProtectedAction(GateActions.exportPlaintext, run, confirm)).rejects.toBe(BIO_ERR);
    expect(run).toHaveBeenCalledTimes(2); // 原始 + 恰好一次重试
    expect(confirm).toHaveBeenCalledTimes(1); // 确认框至多一次
  });

  it("密钥类错误路径中不会出现明文令牌以外的输入残留（取消时签发不出令牌）", async () => {
    // 取消/失败分支 resolve null 或 reject——两者都不可能让 fn 收到假令牌
    const run = okRunButThrows(BIO_ERR);
    const confirmCancelled = vi.fn().mockResolvedValue(null);
    await expect(runProtectedAction(GateActions.settingsSecurity, run, confirmCancelled)).rejects.toBe(BIO_ERR);
    expect((run.mock.calls[0] as unknown[])[0]).toBeNull(); // 原始调用确实不带令牌
  });

  /** 第一次就抛指定错误的执行器 */
  function okRunButThrows(err: string) {
    return vi.fn(async (_token?: string | null) => { throw err; });
  }
});

describe("门反馈可见性契约(Task 2 守护)", () => {
  it("取消/失败文案经 gateErrorMessage 剥前缀后非空,可直接展示", () => {
    for (const raw of [
      `${BIOMETRIC_ERROR_PREFIX}身份验证未通过`,
      `${BIOMETRIC_ERROR_PREFIX}已取消验证`,
      "回退授权无效或已过期",
    ]) {
      expect(gateErrorMessage(raw).length).toBeGreaterThan(0);
    }
  });
});

describe("isGatePending:回退确认框未决状态(Task 3 守护)", () => {
  it("导出存在且初始无未决确认框", () => {
    // 契约测试:模块级未决计数空闲时为 false。窗口内 true→false 的完整
    // 驱动(effective mount + 输入/点击 + 时序)由真机复测脚本覆盖,
    // 此处只守导出面与初始态,避免时序脆弱测试。
    expect(typeof isGatePending).toBe("function");
    expect(isGatePending()).toBe(false);
  });
});
