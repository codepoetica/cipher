#!/usr/bin/env node
/**
 * extension-matrix.mjs — Chrome 多版本跨版本测试矩阵。
 * 每版本：下载 Chrome for Testing → 发现扩展 ID → 注册 NM 桩宿主 → 断言
 * （SW 存活 / 🔑 注入 / 点击填充 / bfcache 前进后退后仍可填充）。
 *
 * 用法: npm run test:extension-matrix
 * 退出码：全部版本 PASS → 0；任一 FAIL → 1。
 */
import { Browser, install, resolveBuildId } from "@puppeteer/browsers";
import puppeteer from "puppeteer-core";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import https from "node:https";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const EXT_DIR = path.join(ROOT, "extension");
const CFT_DIR = path.join(ROOT, ".chrome-for-testing");
// 113=最老 Cft；122=bfcache 端口变更前最后 stable；123=分叉起点；latest=盯未来
const VERSIONS = ["113.0.5672.0", "122.0.6261.111", "123.0.6312.4", "latest"];
// puppeteer-core 25 无法驱动 Chrome 113 的 page target（newPage() 必超时）——harness 限制，非扩展缺陷。
const KNOWN_SKIP = new Set(["113.0.5672.0"]);

const TEST_HTML = `<!doctype html>
<html><head><meta charset="utf-8"><title>cipher matrix test</title></head>
<body>
  <form>
    <input type="text" name="username" id="username">
    <input type="password" name="password" id="password">
  </form>
</body></html>`;

let fail = 0;
function log(ok, msg) {
  console.log(`${ok ? "  ✓" : "  ✗"} ${msg}`);
  if (!ok) fail = 1;
}

// ---------- 桩宿主构建 ----------
function buildStub() {
  const r = spawnSync("cargo", ["build", "-p", "nm-host", "--bin", "stub"], {
    cwd: path.join(ROOT, "src-tauri"),
    stdio: "inherit",
    shell: process.platform === "win32",
  });
  if (r.status !== 0) throw new Error("桩宿主构建失败");
  const exe = process.platform === "win32" ? "stub.exe" : "stub";
  const p = path.join(ROOT, "src-tauri", "target", "debug", exe);
  if (!existsSync(p)) throw new Error(`桩宿主产物缺失: ${p}`);
  return p;
}

// ---------- Chrome for Testing ----------
async function getChrome(buildId) {
  try {
    // @puppeteer/browsers 3.x 的 install 需要具体版本号，不解析 "latest" 这类标签
    const resolved = buildId === "latest" ? await resolveBuildId(Browser.CHROME, undefined, "latest") : buildId;
    const installed = await install({ browser: Browser.CHROME, buildId: resolved, cacheDir: CFT_DIR });
    return installed.executablePath;
  } catch (e) {
    console.log(`  ↻ 跳过 ${buildId}（下载/安装失败: ${e.message?.split("\n")[0] ?? e}）`);
    return null;
  }
}

// ---------- 本地 HTTPS 测试页（manifest 仅匹配 https://*/*，测试页也必须走 https） ----------
function ensureTestCert() {
  const cert = path.join(CFT_DIR, "test-cert.pem");
  const key = path.join(CFT_DIR, "test-key.pem");
  if (existsSync(cert) && existsSync(key)) return { cert, key };
  mkdirSync(CFT_DIR, { recursive: true });
  // Chrome 以 --ignore-certificate-errors 启动，自签证书只需能握手
  const r = spawnSync(
    "openssl",
    ["req", "-x509", "-newkey", "rsa:2048", "-keyout", key, "-out", cert, "-days", "2", "-nodes", "-subj", "/CN=localhost"],
    { stdio: "pipe" }
  );
  if (r.status !== 0) throw new Error(`生成测试证书失败（需要 openssl）: ${r.stderr?.toString()}`);
  return { cert, key };
}

// ---------- NM manifest 安装（测试期覆盖 com.cipher.nmhost 指向桩） ----------
function installNmManifest(extId, stubPath, profile) {
  const manifest = {
    name: "com.cipher.nmhost",
    description: "Cipher 测试桩宿主（extension-matrix 临时注册）",
    path: stubPath,
    type: "stdio",
    allowed_origins: [`chrome-extension://${extId}/`],
  };
  if (process.platform === "win32") {
    const p = path.join(os.tmpdir(), "com.cipher.nmhost.matrix.json");
    writeFileSync(p, JSON.stringify(manifest, null, 2));
    const r = spawnSync(
      "reg",
      ["add", "HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\com.cipher.nmhost", "/ve", "/t", "REG_SZ", "/d", p, "/f"],
      { stdio: "inherit" }
    );
    if (r.status !== 0) throw new Error("注册表写入失败");
    return;
  }
  // POSIX：装进测试 profile 内（矩阵独占、项目内路径）。实测 Chrome/Chrome for
  // Testing 带自定义 --user-data-dir 启动时只从 <user-data-dir>/NativeMessagingHosts
  // 查找原生消息清单（~/Library 下的正式目录一概不读）——写用户目录既无效又危险，
  // profile 内安装让矩阵完全项目内自治，无需备份/还原用户清单。
  const p = path.join(profile, "NativeMessagingHosts", "com.cipher.nmhost.json");
  mkdirSync(path.dirname(p), { recursive: true });
  writeFileSync(p, JSON.stringify(manifest, null, 2));
}

// NM 清单备份/还原：仅 win32 需要（注册表为全局共享，覆盖前必须备份，跑完还原，
// 否则用户本机扩展会一直连到桩）；POSIX 安装在矩阵自己的 profile 内，跑完即弃。
const NM_BACKUP_FILE = path.join(CFT_DIR, "nm-manifest.backup");
const nmBackups = new Map(); // win32：注册表原值（value=null 表示原本不存在，还原时删除）
function backupNmManifest() {
  if (process.platform !== "win32") return;
  const r = spawnSync("reg", ["query", "HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\com.cipher.nmhost", "/ve"], { encoding: "utf8" });
  const m = r.status === 0 ? /REG_SZ\s+(.+)$/m.exec(r.stdout) : null;
  const value = m ? m[1].trim() : null;
  nmBackups.set("win", value);
  // 持久化到磁盘：若本次运行被强杀（finally 未执行），下次启动可由 healLeftoverBackup 自愈。
  // 正常结束由 restoreNmManifest 删除该文件，文件存在即视为「上次未还原」。
  writeFileSync(NM_BACKUP_FILE, JSON.stringify(value));
}
function restoreNmManifest() {
  if (process.platform !== "win32") return;
  const key = "HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\com.cipher.nmhost";
  const backup = nmBackups.get("win");
  if (backup) {
    spawnSync("reg", ["add", key, "/ve", "/t", "REG_SZ", "/d", backup, "/f"], { stdio: "inherit" });
  } else {
    spawnSync("reg", ["delete", key, "/f"], { stdio: "inherit" });
  }
  rmSync(NM_BACKUP_FILE, { force: true }); // 已还原：清除「上次未还原」标记
}
// win32 上次运行异常退出（finally 未执行）时，先用残留备份还原注册表；正常退出无此文件
function healLeftoverBackup() {
  if (process.platform !== "win32" || !existsSync(NM_BACKUP_FILE)) return;
  try {
    const backup = JSON.parse(readFileSync(NM_BACKUP_FILE, "utf8"));
    const key = "HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\com.cipher.nmhost";
    if (backup) {
      spawnSync("reg", ["add", key, "/ve", "/t", "REG_SZ", "/d", backup, "/f"], { stdio: "inherit" });
    } else {
      spawnSync("reg", ["delete", key, "/f"], { stdio: "inherit" });
    }
    console.log("  ↻ 已从残留备份还原 NM 注册表（上次矩阵运行未正常退出）");
  } catch {
    // 备份损坏：不阻断本次运行，走正常备份/覆盖/还原流程
  }
  rmSync(NM_BACKUP_FILE, { force: true });
}

// ---------- 本地测试页（content script 匹配 https://localhost/*，任意路径同一 HTML） ----------
async function startServer() {
  const { cert, key } = ensureTestCert();
  const srv = https.createServer({ cert: readFileSync(cert), key: readFileSync(key) }, (req, res) => {
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
    res.end(TEST_HTML);
  });
  await new Promise((resolve) => srv.listen(0, "127.0.0.1", resolve));
  return srv;
}

// ---------- 单版本断言 ----------
const BTN = 'button[title="使用 Cipher 填充密码"]';

async function launchChrome(chromePath, profile, commonArgs, stubUrl) {
  return puppeteer.launch({
    executablePath: chromePath,
    headless: true,
    args: [...commonArgs, `--user-data-dir=${profile}`],
    ignoreDefaultArgs: ["--disable-extensions"], // 否则扩展被禁
    waitForInitialPage: false, // Chrome 113 headless=new 不建初始 page target，默认 true 会 30s 超时
    // 桩宿主由 Chrome 按清单拉起并继承其环境：注入测试页真实 origin（含随机端口），
    // 让 canned 条目 url 与页面 host（含端口）一致，通过扩展的最终域名校验
    env: { ...process.env, ...(stubUrl ? { CIPHER_STUB_URL: stubUrl } : {}) },
  });
}

async function swAlive(browser) {
  return browser
    .waitForTarget((t) => t.type() === "service_worker", { timeout: 10000 })
    .then(() => true)
    .catch(() => false);
}

async function fillWorks(page) {
  await page.click(BTN);
  return page
    .waitForFunction(() => {
      const pw = document.querySelector('input[type="password"]');
      return pw && pw.value.length > 0;
    }, { timeout: 5000 })
    .then(async () => {
      const username = await page.$eval('input[type="text"]', (el) => el.value);
      const password = await page.$eval('input[type="password"]', (el) => el.value);
      return username === "alice@example.com" && password === "s3cret-pass";
    })
    .catch(() => false);
}

async function runVersion(buildId, chromePath, stubPath, server) {
  console.log(`== Chrome ${buildId} ==`);
  const profile = path.join(CFT_DIR, "profiles", buildId.replace(/\./g, "_"));
  const commonArgs = [
    `--disable-extensions-except=${EXT_DIR}`,
    `--load-extension=${EXT_DIR}`,
    "--no-sandbox",
    "--disable-setuid-sandbox",
    "--disable-dev-shm-usage",
    "--ignore-certificate-errors", // 本地自签 HTTPS 测试页
  ];
  const base = `https://localhost:${server.address().port}`;

  // 阶段 A：裸启动发现扩展 ID（unpacked ID 需加载后才可知；同 profile 下稳定）
  let extId;
  {
    const browser = await launchChrome(chromePath, profile, commonArgs, base);
    try {
      const page = await browser.newPage();
      await page.goto(`${base}/pageA`);
      const sw = await browser.waitForTarget((t) => t.type() === "service_worker", { timeout: 10000 });
      const m = /^chrome-extension:\/\/([a-p]{32})\//.exec(sw.url());
      if (!m) throw new Error(`无法解析扩展 ID: ${sw.url()}`);
      extId = m[1];
    } finally {
      await browser.close();
    }
  }
  console.log(`  扩展 ID: ${extId}`);

  // 阶段 B：备份用户清单 → 全候选目录注册 NM 桩 → 跑断言 → finally 还原
  backupNmManifest();
  installNmManifest(extId, stubPath, profile);
  const browser = await launchChrome(chromePath, profile, commonArgs, base);
  try {
    const page = await browser.newPage();

    log(await swAlive(browser), "SW 存活");

    await page.goto(`${base}/page1`);
    const injected = await page.waitForSelector(BTN, { timeout: 5000 }).then(() => true).catch(() => false);
    log(injected, "🔑 注入");

    if (injected) log(await fillWorks(page), "点击 🔑 填充成功（走 NM 桩全路径）");

    // bfcache 回归：page1 → page2 → history.back() → 🔑 仍可填充
    await page.goto(`${base}/page2`);
    await page.goBack();
    const backBtn = await page.waitForSelector(BTN, { timeout: 5000 }).then(() => true).catch(() => false);
    const backFill = backBtn ? await fillWorks(page) : false;
    log(backBtn && backFill, "bfcache 前进后退后 🔑 仍可填充");
  } finally {
    await browser.close();
    restoreNmManifest(); // 无论成败都还原全部候选目录的 NM 宿主
  }
  console.log();
}

async function main() {
  const stubPath = buildStub();
  const server = await startServer();
  let ran = 0; // 实际进入断言阶段的版本数
  healLeftoverBackup(); // 先自愈上次强杀残留（各版本安装前再各自备份）
  try {
    for (const v of VERSIONS) {
      if (KNOWN_SKIP.has(v)) {
        console.log(`  ↻ SKIP ${v}（已知 harness 限制：puppeteer-core 25 无法创建 Chrome 113 page target）`);
        continue;
      }
      const chrome = await getChrome(v);
      if (!chrome) {
        console.log(`  ↻ 跳过 ${v}（无二进制）`);
        continue;
      }
      try {
        await runVersion(v, chrome, stubPath, server);
        ran++;
      } catch (e) {
        fail = 1;
        console.error(`  ✗ ${v} 失败: ${e.message?.split("\n")[0] ?? e}`);
      }
    }
  } finally {
    server.close();
  }
  if (ran === 0) {
    // 所有版本都未进入断言（下载失败 / 抛错），此时 fail=0 若直接退出会假绿
    console.error("✗ 没有任何版本实际运行（全部下载失败或未进入断言阶段）");
    process.exit(1);
  }
  console.log(fail === 0 ? "✓ 全版本通过" : "✗ 存在失败版本");
  process.exit(fail === 0 ? 0 : 1);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
