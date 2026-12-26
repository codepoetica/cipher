#!/usr/bin/env node
/**
 * 密语 CI 质量门禁：一行命令跑完 4 道检查，任一失败退出非零。
 * 跨平台（Windows / macOS / Linux），无需 shell 依赖。
 *
 * 用法：
 *   npm run ci            # 本地跑全部
 *   npm run ci -- -rust   # 跳过 Rust 侧（纯前端改动时加速）
 *   npm run ci -- -front  # 跳过前端侧（纯 Rust 改动时加速）
 */
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import process from "node:process";

const args = new Set(process.argv.slice(2));
const skipRust = args.has("-rust");
const skipFront = args.has("-front");

const START = "\x1b[36m";
const OK = "\x1b[32m";
const FAIL = "\x1b[31m";
const DIM = "\x1b[2m";
const RESET = "\x1b[0m";

/** 依次执行命令；任一失败立即中止并返回非零。 */
function step(name, cmd, cwd) {
  console.log(`${START}==> ${name}${RESET}`);
  const r = spawnSync(cmd[0], cmd.slice(1), {
    cwd,
    stdio: "inherit",
    shell: process.platform === "win32", // Windows 下 npm/cargo 是 .cmd，需 shell
  });
  if (r.status !== 0) {
    console.error(`${FAIL}✗ ${name} 失败（exit ${r.status}）${RESET}`);
    process.exit(r.status ?? 1);
  }
  console.log(`${OK}✓ ${name}${RESET}`);
}

const root = fileURLToPath(new URL("..", import.meta.url));
const rustDir = root + "src-tauri";

if (!skipRust) {
  step("Rust 单元测试（cargo test）", ["cargo", "test"], rustDir);
  step("Rust 编译检查（cargo check）", ["cargo", "check"], rustDir);
} else {
  console.log(`${DIM}跳过 Rust 侧（-rust）${RESET}`);
}

if (!skipFront) {
  step("Svelte 类型检查（npm run check）", ["npm", "run", "check"], root);
  step("前端构建（npm run build）", ["npm", "run", "build"], root);
} else {
  console.log(`${DIM}跳过前端侧（-front）${RESET}`);
}

// 扩展产物同步门禁：生成必须可复现且与仓库内提交的 *.js 一致，漂移即失败
if (!args.has("-ext")) {
  step("扩展构建（npm run build:extension）", ["npm", "run", "build:extension"], root);
  const dirty = spawnSync("git", ["status", "--porcelain", "--", "extension/src"], {
    cwd: root,
    encoding: "utf8",
  });
  if (dirty.status !== 0 || dirty.stdout.trim()) {
    console.error(
      `${FAIL}✗ 扩展产物与源码不同步：extension/src 下存在未提交的生成差异\n${dirty.stdout}${RESET}`
    );
    process.exit(1);
  }
  console.log(`${OK}✓ 扩展产物同步（extension/src 无漂移）${RESET}`);
} else {
  console.log(`${DIM}跳过扩展产物同步（-ext）${RESET}`);
}

console.log(`${OK}全部门禁通过 ✓${RESET}`);
