#!/usr/bin/env bash
# scripts/check-all-platforms.sh
#
# 本地交叉平台编译检（快速反馈，best-effort）：
#   - 宿主平台：cargo check --all-targets --tests + cargo test 全量
#   - 另两平台：cargo check --target <target>（需 rustup target add）
# 权威门禁是 CI，本脚本仅作为本地便利。交叉 check 可能撞 tauri-build 的 build.rs 小问题。
#
# 用法：
#   ./scripts/check-all-platforms.sh

set -euo pipefail

CARGO_MANIFEST="src-tauri/Cargo.toml"
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color
FAIL=0

info()  { echo -e "${YELLOW}[check-all]${NC} $*"; }
ok()    { echo -e "${GREEN}[PASS]${NC} $*"; }
fail()  { echo -e "${RED}[FAIL]${NC} $*"; FAIL=1; }

run_check() {
    local desc="$1"; shift
    info "▸ $desc"
    if "$@" 2>&1; then
        ok "$desc"
    else
        fail "$desc"
    fi
}

# ── 宿主平台全量 ──────────────────────────────────────────
info "━━━ 宿主平台 ━━━"
run_check "cargo check --all-targets --tests" \
    cargo check --all-targets --tests --manifest-path "$CARGO_MANIFEST"
run_check "cargo test" \
    cargo test --manifest-path "$CARGO_MANIFEST"

# ── 交叉平台 ──────────────────────────────────────────────
case "$(uname -s)" in
    Darwin)
        CROSS_TARGETS=(
            "x86_64-unknown-linux-gnu"
            "x86_64-pc-windows-msvc"
        )
        ;;
    Linux)
        CROSS_TARGETS=(
            "x86_64-apple-darwin"
            "x86_64-pc-windows-msvc"
        )
        ;;
    *)
        info "未知宿主平台 $(uname -s)，跳过交叉检"
        CROSS_TARGETS=()
        ;;
esac

if [ ${#CROSS_TARGETS[@]} -gt 0 ]; then
    info "━━━ 交叉平台 check ━━━"
    for target in "${CROSS_TARGETS[@]}"; do
        if ! rustup target list --installed 2>/dev/null | grep -q "^$target$"; then
            info "目标 $target 未安装，执行 rustup target add $target"
            rustup target add "$target"
        fi
        run_check "cargo check --target $target" \
            cargo check --target "$target" --manifest-path "$CARGO_MANIFEST"
    done
fi

# ── 结果 ──────────────────────────────────────────────────
echo ""
if [ "$FAIL" -ne 0 ]; then
    echo -e "${RED}━━━ 部分检查失败 ━━━${NC}"
    exit 1
else
    echo -e "${GREEN}━━━ 全部通过 ━━━${NC}"
fi