/**
 * 4c 动态调试防护：生产环境禁用 console.log/debug/info。
 * 保留 console.warn/error 供诊断；debug 构建不受影响，便于开发。
 * 作为副作用模块导入（import "$lib/security"），在根 layout 最早阶段生效，
 * 使应用启动即无静默日志可被调试器/注入脚本窃听。
 */

function hardenConsole(): void {
  if (!import.meta.env.PROD) return;
  for (const method of ["log", "debug", "info"] as const) {
    (console as unknown as Record<string, unknown>)[method] = () => {};
  }
}

hardenConsole();
