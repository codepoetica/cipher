#!/usr/bin/env bash
# test-package.sh — 打包前门禁（scripts/package.sh）行为测试
# 用法: npm run test:package
# 覆盖: 正向通过 / CSP 收紧拦截 / nm-host 陈旧自动同步 / rw 中间盘清理 / 启动画面缺失拦截
# 注意: 会在 src/app.html 与 target/ 下临时改动并即时恢复（.bak 备份恢复，不依赖 git；nm-host 需已构建）

set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
pass=0
fail=0

check() { # 名称 期望exit 实际exit
  if [ "$3" -eq "$2" ]; then
    echo "  ✓ $1（exit $3）"
    pass=$((pass + 1))
  else
    echo "  ✗ $1（期望 $2，实际 $3）"
    fail=$((fail + 1))
  fi
}

echo "== 语法检查 =="
if bash -n scripts/package.sh; then echo "  ✓ 语法检查"; pass=$((pass + 1)); else echo "  ✗ 语法检查"; fail=$((fail + 1)); fi

echo "== 1. 正向：当前健康状态应通过门禁 =="
bash scripts/package.sh --verify-only >/dev/null 2>&1
check "正向门禁通过" 0 $?

echo "== 2. CSP 被收紧（缺 wasm-unsafe-eval）应拦截 =="
cp src/app.html src/app.html.bak
sed -i.sedbak "s/script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'/script-src 'self' 'unsafe-inline'/" src/app.html && rm src/app.html.sedbak
bash scripts/package.sh --verify-only >/dev/null 2>&1
check "CSP 收紧被拦截" 1 $?
mv src/app.html.bak src/app.html

echo "== 3. nm-host 后缀陈旧应自动同步 =="
SUFFIX="$ROOT/src-tauri/target/release/nm-host-aarch64-apple-darwin"
SOURCE="$ROOT/src-tauri/target/release/nm-host"
if [ -f "$SUFFIX" ] && [ -f "$SOURCE" ]; then
  cp "$SUFFIX" "$SUFFIX.bak"
  echo JUNK > "$SUFFIX"
  bash scripts/package.sh --verify-only >/dev/null 2>&1
  check "陈旧后缀自动同步" 0 $?
  if cmp -s "$SUFFIX" "$SOURCE"; then echo "  ✓ 同步后哈希一致"; pass=$((pass + 1)); else echo "  ✗ 同步后哈希不一致"; fail=$((fail + 1)); fi
  mv "$SUFFIX.bak" "$SUFFIX"
else
  echo "  （跳过：缺少 nm-host 构建产物，需先 cargo build -p nm-host --release）"
fi

echo "== 4. rw 中间盘残留应清理 =="
JUNK="$ROOT/src-tauri/target/release/bundle/macos/rw.junk.dmg"
touch "$JUNK"
bash scripts/package.sh --verify-only >/dev/null 2>&1
check "rw 中间盘清理" 0 $?
if [ -f "$JUNK" ]; then echo "  ✗ rw 残留未清"; fail=$((fail + 1)); else echo "  ✓ rw 已清理"; pass=$((pass + 1)); fi

echo "== 5. 冷启动画面被移除应拦截 =="
cp src/app.html src/app.html.bak
sed -i.sedbak 's/class="boot-splash"/class="boot-splash-missing"/' src/app.html && rm src/app.html.sedbak
bash scripts/package.sh --verify-only >/dev/null 2>&1
check "启动画面缺失被拦截" 1 $?
mv src/app.html.bak src/app.html

echo "== 6. DMG 产物缺失应拦截 =="
DMG_DIR="$ROOT/src-tauri/target/release/bundle/dmg"
mkdir -p "$DMG_DIR"
# 保护已有真实产物（若存在），测后恢复
REAL_DMG="$(ls "$DMG_DIR"/Cipher_*.dmg 2>/dev/null | head -1)"
if [ -n "$REAL_DMG" ]; then mv "$REAL_DMG" "$REAL_DMG.bak"; fi
bash scripts/package.sh --check-dmg >/dev/null 2>&1
check "无 DMG 时核验拦截" 1 $?
touch "$DMG_DIR/Cipher_1.0.4_aarch64.dmg"
bash scripts/package.sh --check-dmg >/dev/null 2>&1
check "有 DMG 时核验通过" 0 $?
rm -f "$DMG_DIR/Cipher_1.0.4_aarch64.dmg"
if [ -n "$REAL_DMG" ]; then mv "$REAL_DMG.bak" "$REAL_DMG"; fi

echo "----"
echo "通过 $pass / $((pass + fail))"
[ "$fail" -eq 0 ] && echo "✓ 全部通过" || { echo "✗ $fail 项失败"; exit 1; }
