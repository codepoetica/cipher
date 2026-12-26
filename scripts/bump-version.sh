#!/usr/bin/env bash
# bump-version.sh — 一键更新密语版本号
# 用法: ./scripts/bump-version.sh 0.1.1

set -euo pipefail

if [ $# -ne 1 ]; then
  echo "用法: $0 <新版本号>"
  echo "示例: $0 0.2.0"
  exit 1
fi

NEW="$1"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# 校验版本号格式 x.y.z
if ! echo "$NEW" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$'; then
  echo "错误: 版本号格式必须为 x.y.z（如 0.2.0）"
  exit 1
fi

echo "更新版本号至 $NEW ..."

# 1. package.json
sed -i '' "s/\"version\": \".*\"/\"version\": \"$NEW\"/" "$ROOT/package.json"
echo "  ✓ package.json"

# 2. Cargo.toml
sed -i '' "s/^version = \".*\"/version = \"$NEW\"/" "$ROOT/src-tauri/Cargo.toml"
echo "  ✓ src-tauri/Cargo.toml"

# 3. tauri.conf.json
sed -i '' "s/\"version\": \".*\"/\"version\": \"$NEW\"/" "$ROOT/src-tauri/tauri.conf.json"
echo "  ✓ src-tauri/tauri.conf.json"

echo "完成！建议运行 npm run ci 确认无问题。"