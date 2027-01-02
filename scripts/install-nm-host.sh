#!/bin/bash
# 安装 Native Messaging Host manifest（macOS）
# 开发模式：使用 target/debug/nm-host
# 生产模式：先运行 npm run tauri build 和 cargo build -p nm-host --release

set -e

# 优先使用 App bundle 内的 nm-host（生产环境），回退到项目目录
if [ -f "/Applications/Cipher.app/Contents/MacOS/nm-host" ]; then
  NM_HOST_PATH="/Applications/Cipher.app/Contents/MacOS/nm-host"
elif [ -f "/Users/sunquan/workspace/ai/cipher/src-tauri/target/release/nm-host" ]; then
  NM_HOST_PATH="/Users/sunquan/workspace/ai/cipher/src-tauri/target/release/nm-host"
else
  NM_HOST_PATH="/Users/sunquan/workspace/ai/cipher/src-tauri/target/debug/nm-host"
fi

MANIFEST_DIR="$HOME/Library/Application Support/Google/Chrome/NativeMessagingHosts"
MANIFEST_PATH="$MANIFEST_DIR/com.cipher.nmhost.json"

mkdir -p "$MANIFEST_DIR"

cat > "$MANIFEST_PATH" << EOF
{
  "name": "com.cipher.nmhost",
  "description": "Cipher 密码管理器 Native Messaging Host",
  "path": "${NM_HOST_PATH}",
  "type": "stdio",
  "allowed_origins": ["chrome-extension://inpllfljcinmpamljabkcijndjjbglac/", "chrome-extension://cfipgiadppdgbocbhhklaohphkdkgpka/"]
}
EOF

echo "NM Host manifest installed at $MANIFEST_PATH"
echo "Extension ID: inpllfljcinmpamljabkcijndjjbglac"