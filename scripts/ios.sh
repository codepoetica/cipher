#!/usr/bin/env bash
# iOS 模拟器构建/运行统一入口(模拟器优先,spec 2026-08-29-ios-build-baseline)。
#
# 用法:
#   scripts/ios.sh check   # RUSTC 钉死 → cargo check --target aarch64-apple-ios(跨编可绿)
#   scripts/ios.sh build   # 前端产物 + tauri ios build --target aarch64-sim --no-sign(模拟器 .app)
#   scripts/ios.sh run     # build + simctl boot/install/launch + 10 秒进程存活断言
#
# 工具链背景(E0463 根因):PATH 中 Homebrew rust(1.89,无 iOS target)抢占 rustc/cargo,
# 跨编报 core/std 缺失,且失败产物被 target 缓存重放放大。本脚本仅在本进程内:
#   1) 把 ~/.cargo/bin 提到 PATH 最前(cargo 用 rustup shim,版本与 RUSTC 一致);
#   2) export RUSTC=$(rustup which rustc) 钉死编译器。
# 桌面构建路径(npm run tauri build / package.sh)不经过本脚本,零影响。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CHECK_TRIPLE="aarch64-apple-ios"        # check 态:通用 iOS 跨编目标
CLI_TARGET="aarch64-sim"                # tauri ios build --target 只接受 aarch64|aarch64-sim|x86_64
SIM_TRIPLE="aarch64-apple-ios-sim"      # 模拟器 cargo triple
SIM_OUT_DIR="$ROOT/src-tauri/gen/apple/build/arm64-sim"  # tauri CLI 的模拟器 .app 输出目录
BUNDLE_ID="com.local.passwordvault"

fail() { echo "✗ $1" >&2; exit 1; }

# ---- 工具链钉死(必须在任何 cargo/rustc 调用之前) ----
export PATH="$HOME/.cargo/bin:$PATH"
command -v rustup >/dev/null || fail "未找到 rustup(~/.cargo/bin),请先安装 rustup 工具链"
# 先赋值再判空后 export:export 内建会吞掉命令替换的失败退出码,守卫必须放在赋值上
RUSTC_BIN="$(rustup which rustc)" || fail "rustup which rustc 失败"
[ -n "$RUSTC_BIN" ] || fail "rustup which rustc 返回空(rustup 工具链未就绪)"
export RUSTC="$RUSTC_BIN"
rustup target add "$CHECK_TRIPLE" "$SIM_TRIPLE" >/dev/null || fail "rustup target add 失败(需要 $CHECK_TRIPLE 与 $SIM_TRIPLE)"
echo "RUSTC=$RUSTC ($("$RUSTC" --version))"

# 定位模拟器 .app:覆盖 tauri CLI 的 gen/apple/build(含 xcarchive 深层)与
# target/<SIM_TRIPLE>/ 两处产物位置,按 mtime 取最新;一个都没有则中文报错退出。
find_app() {
  local app=""
  app="$(
    find "$ROOT/src-tauri/gen/apple/build" "$ROOT/src-tauri/target/$SIM_TRIPLE" \
      -maxdepth 6 -type d -name '*.app' 2>/dev/null |
      while IFS= read -r a; do stat -f '%m %N' "$a" 2>/dev/null || true; done |
      sort -rn | head -1 | cut -d' ' -f2-
  )" || true
  [ -n "$app" ] || fail "未找到 .app 产物(已搜索 src-tauri/gen/apple/build 与 src-tauri/target/$SIM_TRIPLE 全部层级)"
  echo "$app"
}

# 选模拟器:优先已 booted 的 iPhone,否则取首个可用 iPhone。
pick_sim() {
  local udid=""
  udid="$(xcrun simctl list devices available 2>/dev/null \
    | grep 'Booted' | grep 'iPhone' \
    | sed -nE 's/^.*\(([0-9A-Fa-f]{8}-([0-9A-Fa-f]{4}-){3}[0-9A-Fa-f]{12})\).*$/\1/p' \
    | head -1 || true)"
  if [ -z "$udid" ]; then
    udid="$(xcrun simctl list devices available 2>/dev/null \
      | grep 'iPhone' \
      | sed -nE 's/^.*\(([0-9A-Fa-f]{8}-([0-9A-Fa-f]{4}-){3}[0-9A-Fa-f]{12})\).*$/\1/p' \
      | head -1 || true)"
  fi
  [ -n "$udid" ] || fail "无可用 iPhone 模拟器(xcrun simctl list devices available 中没有 iPhone)"
  echo "$udid"
}

# 离线 swift-rs 镜像:tauri 构建脚本内 swift build 需从 GitHub clone swift-rs;
# 本机访问不了 GitHub 时,用 git insteadOf 把该 URL 重写到本地裸仓库镜像。
# 镜像首次从任一已存在的 swift-rs 仓库副本(target 下构建缓存)播种;缺失则跳过
# (联网环境无需镜像)。
setup_swift_rs_mirror() {
  local mirror="$ROOT/src-tauri/target/swift-rs-mirror"
  if [ ! -d "$mirror" ]; then
    local seed
    seed="$(find "$ROOT/src-tauri/target" -maxdepth 9 -type d -name 'swift-rs-*' -path '*repositories*' 2>/dev/null | head -1 || true)"
    [ -n "$seed" ] || return 0
    mkdir -p "$ROOT/src-tauri/target"
    cp -R "$seed" "$mirror" 2>/dev/null || return 0
  fi
  export GIT_CONFIG_COUNT=1
  export GIT_CONFIG_KEY_0="url.$mirror.insteadOf"
  export GIT_CONFIG_VALUE_0="https://github.com/Brendonovich/swift-rs"
  echo "swift-rs 离线镜像已启用: $mirror"
}

# 自动化冒烟:启动后 10 秒内进程必须存活,否则按闪退失败。
# 探测双通道:sim 内 launchctl 的 bundle id 服务项;宿主 ps 的 Cipher.app 进程(任一在即存活)。
alive_smoke() {
  local sim="$1" i
  echo "冒烟(自动):观察进程 10 秒是否闪退…"
  for i in $(seq 1 10); do
    sleep 1
    if ! xcrun simctl spawn "$sim" launchctl list 2>/dev/null | grep -q "$BUNDLE_ID" \
      && ! pgrep -f "Cipher.app/Cipher" >/dev/null 2>&1; then
      fail "应用在启动后 ${i}s 内退出(闪退)。请复跑 scripts/ios.sh run 并查看模拟器日志"
    fi
  done
  echo "✓ 进程存活 10 秒,未闪退"
}

case "${1:-}" in
  check)
    cargo check --manifest-path "$ROOT/src-tauri/Cargo.toml" --target "$CHECK_TRIPLE" \
      || fail "cargo check --target $CHECK_TRIPLE 失败(若报 E0463 请确认 RUSTC 已钉死为 rustup 的 rustc)"
    echo "✓ iOS 目标($CHECK_TRIPLE)编译通过"
    ;;
  build)
    STAMP="$(date +%s)"
    setup_swift_rs_mirror
    (cd "$ROOT" && npm run build) || fail "前端构建失败(npm run build)"
    # 关键 1:自行按发布形态构建静态库(tauri-cli 2.11.4 的 ios build 不启用
    # tauri/custom-protocol,缺失时 tauri-build 置 dev=true,运行时请求 devUrl
    # http://localhost:1420 而非内嵌资源;且 tauri-build 不为 frontendDist 注册
    # rerun-if-changed,前端变更不会触发重嵌入)。touch 库根源码强制 lib 重建,
    # 使 codegen 重新读取 build/,内嵌最新前端。
    touch "$ROOT/src-tauri/src/lib.rs"
    (cd "$ROOT/src-tauri" && cargo build --release --target "$SIM_TRIPLE" --features tauri/custom-protocol) \
      || fail "cargo build --target $SIM_TRIPLE --features tauri/custom-protocol 失败"
    # 关键 2:刷新 xcodebuild 实际链接的静态库。CLI 只把产物放在 target/<triple>/release/,
    # 不更新 gen/apple/Externals/arm64/release/libapp.a(实测冻结在 2026-08-09),
    # 不覆盖则 .app 永远链接 8/9 时代前端。
    LIB_SRC="$ROOT/src-tauri/target/$SIM_TRIPLE/release/libtauri_app_lib.a"
    LIB_DST="$ROOT/src-tauri/gen/apple/Externals/arm64/release/libapp.a"
    [ -f "$LIB_SRC" ] || fail "未找到 cargo 产物 $LIB_SRC"
    cp -f "$LIB_SRC" "$LIB_DST" || fail "刷新 Externals/libapp.a 失败"
    # 前端自同步:把最新 build/ 同步进 gen/apple/assets(xcodebuild 以 folder-reference
    # 打包该目录),保证资源通道内容与嵌入内容同源。
    rm -rf "$ROOT/src-tauri/gen/apple/assets"
    mkdir -p "$ROOT/src-tauri/gen/apple/assets"
    cp -R "$ROOT/build/" "$ROOT/src-tauri/gen/apple/assets/" || fail "同步 build/ → gen/apple/assets 失败"
    [ -f "$ROOT/src-tauri/gen/apple/assets/index.html" ] || fail "前端同步后 gen/apple/assets/index.html 缺失,同步无效"
    # 清掉上次产物:tauri CLI 对已存在的 .app 直接 rename,非空目录会报 os error 66
    # (gen/apple/build 全部为构建产物,已被 src-tauri/.gitignore 忽略)
    rm -rf "$SIM_OUT_DIR" "$ROOT/src-tauri/gen/apple/build/tauri-app_iOS.xcarchive"
    # CLI 构建:cargo 增量跳过,xcodebuild 归档并链接刷新后的 libapp.a
    # (CLI 变体:本仓库仅 npx tauri 可用,无 cargo-tauri;失败即 fail 退出)
    (cd "$ROOT" && npx tauri ios build --target "$CLI_TARGET" --no-sign --ci) \
      || fail "tauri ios build --target $CLI_TARGET 失败"
    APP="$(find_app)"
    # 成功判据:产物存在且 mtime 不早于本次构建起点(杜绝把历史残留当本次产物回显成功)
    APP_MTIME="$(stat -f %m "$APP")"
    [ "${APP_MTIME:-0}" -ge "$STAMP" ] \
      || fail "产物 .app($APP)mtime(${APP_MTIME})早于本次构建起点(${STAMP}),疑似陈旧产物,判失败"
    echo "✓ iOS 模拟器构建完成: $APP"
    ;;
  run)
    "$0" build || fail "run 依赖的 build 阶段失败"
    SIM="$(pick_sim)"
    echo "使用模拟器: $SIM"
    xcrun simctl boot "$SIM" 2>/dev/null || true
    xcrun simctl bootstatus "$SIM" -b >/dev/null || fail "模拟器 $SIM 启动超时(bootstatus)"
    APP="$(find_app)"
    # 消除陈旧包:安装前先卸载旧包(幂等,未装过则忽略);副作用是沙盒数据一并清空
    xcrun simctl uninstall "$SIM" "$BUNDLE_ID" 2>/dev/null || true
    xcrun simctl install "$SIM" "$APP" || fail "安装 .app 到模拟器失败: $APP"
    # 安装完整性:tauri v2 前端资源以 brotli 压缩嵌入二进制,明文 grep 中文串恒为 0 不可作判据;
    # 改为校验容器内二进制与本次构建产物 SHA256 逐字节一致
    INSTALLED="$(xcrun simctl get_app_container "$SIM" "$BUNDLE_ID" app 2>/dev/null)" \
      || fail "未获取到已安装容器路径"
    [ -n "$INSTALLED" ] || fail "未获取到已安装容器路径"
    BIN_NAME="$(basename "$APP" .app)"
    A_SHA="$(shasum -a 256 "$APP/$BIN_NAME" | cut -d' ' -f1)"
    B_SHA="$(shasum -a 256 "$INSTALLED/$BIN_NAME" | cut -d' ' -f1)"
    [ "$A_SHA" = "$B_SHA" ] \
      || fail "容器内二进制与本次构建产物不一致(容器 $B_SHA != 产物 $A_SHA),安装到陈旧包"
    xcrun simctl launch "$SIM" "$BUNDLE_ID" || fail "启动 $BUNDLE_ID 失败"
    echo "✓ 已在模拟器 $SIM 启动 $BUNDLE_ID(容器二进制 = 本次构建产物,$A_SHA)"
    alive_smoke "$SIM"
    ;;
  *)
    echo "用法: scripts/ios.sh check|build|run"
    exit 1
    ;;
esac
