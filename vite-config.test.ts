import { describe, expect, it } from "vitest";
import { resolveConfig, type ConfigEnv, type UserConfig } from "vite";
import config from "./vite.config";

async function resolvedConditions(command: ConfigEnv["command"], mode: string) {
  const env: ConfigEnv = {
    command,
    mode,
    isSsrBuild: false,
    isPreview: false,
  };
  const userConfig = typeof config === "function" ? await config(env) : config;
  const resolved = await resolveConfig(
    { ...(userConfig as UserConfig), configFile: false },
    command,
    mode,
  );
  return resolved.resolve.conditions;
}

describe("Vite client package resolution", () => {
  it.each([
    ["serve", "development"],
    ["build", "production"],
  ] as const)("keeps browser defaults during %s", async (command, mode) => {
    const conditions = await resolvedConditions(command, mode);

    expect(conditions).toEqual(expect.arrayContaining(["module", "browser", "svelte"]));
  });
});
