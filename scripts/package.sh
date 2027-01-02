#!/usr/bin/env bash
# package.sh — 打包前门禁校验 + 自动升版本 + 打包 + 产物核验
# 用法:
#   npm run package              # 自动升版本 → 校验 → 打包 → 核验
#   bash scripts/package.sh --verify-only   # 仅打包前校验（不打包，不升版本）
#   bash scripts/package.sh --bump-only     # 仅升版本 + git tag
#   VERSION_BUMP=minor bash scripts/package.sh --bump-only  # 升 minor
#   VERSION_BUMP=no npm run package         # 跳过升版本，仅打包
#
# 版本升级规则:
#   每次正式打包自动升版本 + 打 git tag。
#   模式: VERSION_BUMP=patch(default) | minor | major | no
#   注意: 升版后不会自动 push，需手动 git push --tags
#
# 打包前校验项（任一不满足即中止）:
#   1. CSP script-src 含 'unsafe-inline' 'wasm-unsafe-eval'
#      —— 否则 SvelteKit 启动内联脚本被拦，打包后白屏
#   2. 前端产物 build/index.html 存在
# 自动修复项:
#   3. nm-host 后缀二进制与最新构建同步
#      —— 否则 bundle 静默携带旧 nm-host（target/release/nm-host-<triple> 才是真正被打包的）
#   4. 清理 create-dmg 泄漏的挂载与中间盘 rw.*.dmg
# 打包后核验:
#   5. bundle 内 nm-host 哈希 == 最新构建（tauri build 会重编 nm-host，源变更时后缀会变陈旧）

set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RELEASE="$ROOT/src-tauri/target/release"
MACOS_DIR="$RELEASE/bundle/macos"
# BUNDLE_NM 已移除：DMG 构建成功后 tauri 2.11 会消费 bundle/macos/Cipher.app，
# 核验改走 verify_bundle 直接挂载 DMG 比对内嵌 nm-host。

# ── 版本升级 ──────────────────────────────────────────────
# 规则：每次正式打包自动升版本 + 打 tag
#   模式: VERSION_BUMP=patch|minor|major  (默认 patch)
#   跳过: VERSION_BUMP=no 或设置 VERSION_SKIP_BUMP=1
# 注意: 升版后被打包的版本号提交不会 push，需手动 git push --tags
bump_version() {
  local mode="${VERSION_BUMP:-patch}"
  [ "$mode" = "no" ] && { echo "  ↻ 版本跳过（VERSION_BUMP=no）"; return 0; }

  local v
  # node 不认 MSYS 的 /d/ 风格路径，cd 进 ROOT 后用相对路径（macOS 下同样成立）
  v="$(cd "$ROOT" && node -p "require('./package.json').version")"
  [ -n "$v" ] && [ "$v" != "undefined" ] || { echo "  ✗ 无法读取 package.json 版本"; return 1; }

  local major minor patch
  IFS='.' read -r major minor patch <<< "$v"
  case "$mode" in
    major) major=$((major + 1)); minor=0; patch=0 ;;
    minor) minor=$((minor + 1)); patch=0 ;;
    patch) patch=$((patch + 1)) ;;
    *) echo "  ✗ 未知版本模式: ${mode}（支持: patch|minor|major|no）"; return 1 ;;
  esac
  local next="${major}.${minor}.${patch}"

  echo "  ⏫ ${v} → ${next} (${mode})"
  (cd "$ROOT" && node -e "
    const fs = require('fs');
    for (const p of ['package.json', 'src-tauri/tauri.conf.json']) {
      const j = JSON.parse(fs.readFileSync(p, 'utf8'));
      j.version = '$next';
      fs.writeFileSync(p, JSON.stringify(j, null, 2) + '\n');
    }
    const cargo = 'src-tauri/Cargo.toml';
    fs.writeFileSync(cargo, fs.readFileSync(cargo, 'utf8').replace(/^version = \".*\"/m, 'version = \"$next\"'));
  ") || return 1
  echo "  ✓ 3 文件已同步到 v${next}"

  git add "$ROOT/package.json" "$ROOT/src-tauri/tauri.conf.json" "$ROOT/src-tauri/Cargo.toml"
  git commit -m "chore(release): bump to v${next}" --no-verify
  git tag -f "v${next}"
  echo "  ✓ git tag v${next} 已创建（未 push，需手动推送）"
}

# 目标三元组：以 rustc 检测为准，检测失败回退 aarch64-apple-darwin
HOST_TRIPLE="$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')"
[ -n "$HOST_TRIPLE" ] || HOST_TRIPLE="aarch64-apple-darwin"
SUFFIX_BIN="$RELEASE/nm-host-$HOST_TRIPLE"

# 平台识别：Git Bash(uname -s = MINGW*/MSYS*/CYGWIN*)、macOS = Darwin、Linux = Linux
detect_platform() {
  case "$(uname -s 2>/dev/null)" in
    Darwin) echo "macos" ;;
    MINGW*|MSYS*|CYGWIN*) echo "windows" ;;
    Linux) echo "linux" ;;
    *) echo "unknown" ;;
  esac
}
PLATFORM="$(detect_platform)"

FAIL=0

check_csp() {
  local req="script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'"
  local ok=1
  for f in "$ROOT/src/app.html" "$ROOT/src-tauri/tauri.conf.json"; do
    if ! grep -qF "$req" "$f"; then
      echo "  ✗ $f 的 CSP 缺 ${req}（打包后 SvelteKit 启动内联脚本被拦 → 白屏）"
      ok=0
    fi
  done
  [ "$ok" -eq 1 ] && echo "  ✓ CSP script-src 含 'unsafe-inline' 'wasm-unsafe-eval'"
  [ "$ok" -eq 1 ] || FAIL=1
}

check_frontend() {
  if [ -f "$ROOT/build/index.html" ]; then
    echo "  ✓ 前端产物存在（build/index.html）"
  else
    echo "  ✗ build/index.html 缺失，请先 npm run build"
    FAIL=1
  fi
}

check_splash() {
  if grep -qF 'class="boot-splash"' "$ROOT/src/app.html"; then
    echo "  ✓ 冷启动画面存在（app.html 内联 boot-splash）"
  else
    echo "  ✗ src/app.html 缺 boot-splash —— 主 JS 包加载完成前 body 无背景，冷启动白屏"
    FAIL=1
  fi
}

sync_nm_host() {
  if [ ! -f "$SUFFIX_BIN" ]; then
    if [ -f "$RELEASE/nm-host" ]; then
      cp "$RELEASE/nm-host" "$SUFFIX_BIN"
      echo "  ✓ 已生成 ${SUFFIX_BIN}（缺失，从最新构建复制）"
    else
      echo "  ✗ nm-host 未构建（无 $RELEASE/nm-host），先 cargo build -p nm-host --release"
      FAIL=1
    fi
  elif [ -f "$RELEASE/nm-host" ] && ! cmp -s "$RELEASE/nm-host" "$SUFFIX_BIN"; then
    cp "$RELEASE/nm-host" "$SUFFIX_BIN"
    echo "  ✓ 已同步 ${SUFFIX_BIN}（与最新构建哈希不一致）"
  else
    echo "  ✓ nm-host 后缀二进制与最新构建一致"
  fi
}

# Windows：externalBin 需要 target/release/nm-host-<triple>.exe
sync_nm_host_windows() {
  local triple suffix
  triple="$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')"
  [ -n "$triple" ] || triple="x86_64-pc-windows-msvc"
  suffix="$RELEASE/nm-host-$triple.exe"
  if [ ! -f "$RELEASE/nm-host.exe" ]; then
    echo "  ✗ nm-host 未构建（无 $RELEASE/nm-host.exe），先 cargo build -p nm-host --release"
    FAIL=1
  elif [ ! -f "$suffix" ] || ! cmp -s "$RELEASE/nm-host.exe" "$suffix"; then
    cp "$RELEASE/nm-host.exe" "$suffix"
    echo "  ✓ 已同步 ${suffix}（与最新构建一致）"
  else
    echo "  ✓ nm-host 后缀二进制与最新构建一致"
  fi
}

clean_dmg() {
  local cleaned=0
  for m in /Volumes/dmg.*; do
    [ -d "$m" ] || continue
    hdiutil detach -force "$m" >/dev/null 2>&1
    rmdir "$m" 2>/dev/null
    echo "  ✓ 已卸载泄漏挂载 $m"
    cleaned=1
  done
  if ls "$MACOS_DIR"/rw.*.dmg >/dev/null 2>&1; then
    rm -f "$MACOS_DIR"/rw.*.dmg
    echo "  ✓ 已清理中间盘 rw.*.dmg"
    cleaned=1
  fi
  [ "$cleaned" -eq 1 ] || echo "  ✓ 无泄漏挂载/中间盘"
}

verify() {
  echo "== 打包前校验 =="
  check_csp
  check_frontend
  check_splash
  case "$PLATFORM" in
    macos) sync_nm_host; clean_dmg ;;
    windows) sync_nm_host_windows ;;
    *) echo "  ✗ 不支持的平台: $PLATFORM"; FAIL=1 ;;
  esac
  if [ "$FAIL" -ne 0 ]; then
    echo "✗ 打包前校验未通过，已中止。"
    exit 1
  fi
  echo "✓ 打包条件全部满足，可以打包。"
}

check_dmg() {
  local dmg
  dmg="$(find "$RELEASE/bundle/dmg" -maxdepth 1 -name 'Cipher_*.dmg' 2>/dev/null | head -1)"
  if [ -n "$dmg" ]; then
    echo "  ✓ DMG 产物存在（$(basename "$dmg")）"
  else
    echo "  ✗ bundle/dmg 下无 Cipher_*.dmg —— 打包未产出 DMG，产物不完整"
    return 1
  fi
}

verify_bundle() {
  echo "== 产物核验 =="
  # 核验对象是 DMG 内嵌 app 的 nm-host，而非 bundle/macos/Cipher.app：
  # tauri 2.11 起 DMG 构建成功后会把该 loose app 当作中间产物消费（仅在失败时残留），
  # 所以检查 loose app 路径会对每次成功打包误报。
  local dmg mount_dir nm_in_dmg
  dmg="$(find "$RELEASE/bundle/dmg" -maxdepth 1 -name 'Cipher_*.dmg' 2>/dev/null | head -1)"
  [ -n "$dmg" ] || { echo "  ✗ bundle/dmg 下无 Cipher_*.dmg —— 打包未产出 DMG，产物不完整"; exit 1; }
  echo "  ✓ DMG 产物存在（$(basename "$dmg")）"

  mount_dir="$(mktemp -d /tmp/cipher-verify.XXXXXX)"
  if ! hdiutil attach -readonly -nobrowse -mountpoint "$mount_dir" "$dmg" >/dev/null 2>&1; then
    rmdir "$mount_dir" 2>/dev/null
    echo "  ✗ 无法挂载 DMG 核验"
    exit 1
  fi
  nm_in_dmg="$mount_dir/Cipher.app/Contents/MacOS/nm-host"
  if [ ! -f "$nm_in_dmg" ]; then
    hdiutil detach -force "$mount_dir" >/dev/null 2>&1
    rmdir "$mount_dir" 2>/dev/null
    echo "  ✗ DMG 内无 nm-host（${nm_in_dmg}）"
    exit 1
  fi
  if [ -f "$RELEASE/nm-host" ] && ! cmp -s "$RELEASE/nm-host" "$nm_in_dmg"; then
    echo "  ✗ DMG 内 nm-host 与最新构建不一致（tauri build 重编了 nm-host 但后缀二进制未同步）"
    echo "    修复：重新运行 npm run package（会自动同步后缀后重打，本次已产出为中间产物）"
    hdiutil detach -force "$mount_dir" >/dev/null 2>&1
    rmdir "$mount_dir" 2>/dev/null
    exit 1
  fi
  echo "  ✓ DMG 内 nm-host 与最新构建一致（$(shasum -a 256 "$nm_in_dmg" | cut -c1-12)）"
  hdiutil detach -force "$mount_dir" >/dev/null 2>&1
  rmdir "$mount_dir" 2>/dev/null
  echo "✓ 打包完成并核验通过。"
}

# DMG 打包存在已知间歇失败：bundle_dmg.sh 的 find_mount_dir 在 attach 后立即查
# hdiutil info，偶发查不到挂载点 → 直接 exit 1 并泄漏挂载/中间盘。此类失败清理后
# 重跑即过，故失败时清理泄漏并重试；非 DMG 步骤失败则直接中止。
build_with_retry() {
  local attempt=0
  local log
  local rc
  while :; do
    attempt=$((attempt + 1))
    echo "== 开始打包（第 ${attempt}/3 次尝试） =="
    log="$(cd "$ROOT" && npm run tauri build 2>&1)"
    rc=$?
    if [ "$rc" -eq 0 ]; then
      echo "$log" | tail -6
      return 0
    fi
    echo "$log" | tail -12
    if ! echo "$log" | grep -q "bundle_dmg.sh"; then
      echo "  ✗ 失败非 DMG 步骤（exit ${rc}），不重试。"
      return 1
    fi
    if [ "$attempt" -ge 3 ]; then
      echo "  ✗ DMG 打包连续失败 ${attempt} 次。请手动检查 /Volumes/dmg.* 与 rw.*.dmg 后重跑。"
      return 1
    fi
    echo "  ↻ DMG 步骤失败（疑似 create-dmg 挂载竞态），清理泄漏后重试…"
    clean_dmg
  done
}

build_windows() {
  echo "== 开始打包 Windows 安装包 =="
  (cd "$ROOT/src-tauri" && cargo build -p nm-host --release 2>&1 | tail -3) || return 1
  sync_nm_host_windows   # build 可能更新 nm-host.exe，重新同步后缀
  (cd "$ROOT" && npm run tauri build 2>&1 | tail -8) || return 1
}

verify_windows() {
  echo "== 产物核验 =="
  local version msi nsis
  version="$(cd "$ROOT" && node -p "require('./package.json').version")"
  msi="$(find "$RELEASE/bundle/msi" -maxdepth 1 -name "Cipher_${version}_*.msi" 2>/dev/null | head -1)"
  nsis="$(find "$RELEASE/bundle/nsis" -maxdepth 1 -name "Cipher_${version}_*-setup.exe" 2>/dev/null | head -1)"
  [ -n "$msi" ] && echo "  ✓ MSI 存在（$(basename "$msi")）" || { echo "  ✗ bundle/msi 下无 Cipher_${version}_*.msi"; return 1; }
  [ -n "$nsis" ] && echo "  ✓ NSIS 存在（$(basename "$nsis")）" || { echo "  ✗ bundle/nsis 下无 Cipher_${version}_*-setup.exe"; return 1; }
  echo "✓ Windows 打包完成并核验通过。"
}

main() {
  case "${1:-}" in
    --verify-only)
      verify
      exit 0;;
    --check-dmg)
      echo "== DMG 产物核验 =="
      check_dmg
      exit $?;;
    --bump-only)
      bump_version
      exit $?;;
  esac
  bump_version
  verify
  case "$PLATFORM" in
    macos) build_with_retry || exit 1; verify_bundle ;;
    windows) build_windows || exit 1; verify_windows ;;
    *) echo "✗ 不支持的平台: ${PLATFORM}，中止。"; exit 1 ;;
  esac
}

main "$@"
