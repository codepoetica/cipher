<div align="center">
  <img src="docs/assets/banner.png" width="700" alt="密语 · Cipher —— 本地加密 · 全程离线 · 开源">
</div>

# 密语 · Cipher

本地优先的密码管理器。默认全离线、无云、无遥测；泄露检测与 WebDAV 同步为可选联网功能（详见 [SECURITY.md](SECURITY.md) 的「网络行为」）。

**支持平台：** macOS（aarch64）· Windows 11（x64）· Linux（Wayland/X11）

## 功能

- **保险库：** 主密码 + Argon2id（64 MiB, 3 轮）+ AES-256-GCM 加密单文件 `vault.enc`
- **条目管理：** 增删改查、分类、星标收藏、垃圾箱（可恢复/清空）
- **密码生成器：** 可配置长度、字符集、排除字符
- **导入/导出：** CSV / JSON 双向
- **主题：** 深色 / 亮色 / 跟随系统
- **安全：** 自动锁定（可配置空闲时长）、剪贴板自动清除（30 秒）
- **助手：** 离线密码健康扫描（弱 / 重复 / 到期）、TOTP 验证码、密码到期提醒
- **生物解锁：** Touch ID / Windows Hello（Linux 暂不支持，fail-closed）
- **紧急恢复码：** 主密码遗忘时重置访问权（原加密数据不可恢复，仅重置使用权限）
- **加密备份：** 轮转保留、首次备份提醒
- **二维码传输：** 电脑 ⇄ 手机 动态码流 / 静态 QR（无网 / 无数据线场景）
- **Chrome 扩展填充：** Chrome Native Messaging Host，`nm-host` 辅助进程代理
- **可选联网：** HIBP 泄露检测（k-anonymity，仅发送哈希前缀）、自建 WebDAV 同步 / 异地备份——默认不开启，需自行配置

## 架构

```
tauri-app/
├── package.json          — SvelteKit 前端（Vite 6 + adapter-static）
├── src/                  — 前端（Svelte 5 + TypeScript）
├── src-tauri/            — 后端（Tauri 2 + Rust）
│   ├── src/
│   │   ├── lib.rs        — 主入口：Tauri 命令、AppState、setup
│   │   ├── main.rs       — 桌面入口点
│   │   ├── vault.rs      — 保险库逻辑（搜索、加解密、序列化）
│   │   ├── crypto.rs     — Argon2id + AES-256-GCM 原语
│   │   ├── secfs.rs      — 安全文件系统操作（防泄露、权限控制）
│   │   ├── nm.rs         — Native Messaging 帧协议 & 请求处理
│   │   ├── backup.rs     — 加密备份轮转
│   │   ├── recovery.rs   — 紧急恢复码生成与验证
│   │   ├── password.rs   — 密码生成器
│   │   ├── audit.rs      — 操作审计日志（健康扫描见 lib.rs 的 scan_health）
│   │   ├── phish.rs      — 钓鱼检测启发式
│   │   ├── weak_passwords.rs — 弱密码检查
│   │   ├── import_export.rs  — CSV/JSON 导入导出
│   │   ├── hello.rs      — 生物解锁 UI 流程
│   │   └── platform/     — 跨平台抽象层（门面模式）
│   │       ├── transport.rs  — 门面：启动 socket/pipe 服务
│   │       ├── biometrics.rs — 门面：生物识别
│   │       ├── capture.rs    — 门面：屏幕/窗口捕获
│   │       ├── clipboard.rs  — 门面：剪贴板操作
│   │       ├── macos.rs      — macOS (Unix socket + LOCAL_PEERCRED)
│   │       ├── linux.rs      — Linux (Unix socket + SO_PEERCRED)
│   │       └── windows.rs    — Windows (命名管道 + GetNamedPipeClientProcessId)
│   └── nm-host/          — Chrome Native Messaging 外部助手（Rust 二进制）
└── scripts/              — 构建/打包/CI 脚本
    ├── package.sh        — 平台分发打包（DMG / MSI+NSIS）
    ├── test-package.sh   — 打包预检
    ├── check-all-platforms.sh — 交叉编译检查
    └── ci-check.mjs      — CI 门禁
```

### 跨平台抽象层

平台相关代码通过 `platform/` 模块的门面模式隔离：

| 模块 | macOS | Windows | Linux | iOS 回退 |
|------|-------|---------|-------|----------|
| `transport` | Unix socket + LOCAL_PEERCRED | 命名管道 + GetNamedPipeClientProcessId | Unix socket + SO_PEERCRED | 空 stub |
| `biometrics` | LocalAuthentication | Windows Hello | 不支持（fail-closed） | Face ID（tauri-plugin-biometric） |
| `capture` | ScreenCaptureKit | 窗口枚举 | 不支持（空操作） | 空 stub |
| `clipboard` | NSPasteboard | 标准剪贴板 | 基础剪贴板（无历史保护） | 空 stub |

消费方只 import `platform::`，不直接调平台实现文件。

## 开发

```bash
npm install
npm run tauri dev
```

## 测试

```bash
# 前端测试
npm run test

# 后端测试
cd src-tauri && cargo test

# 完整测试（前端构建 + 后端测试）
npm run build && cd src-tauri && cargo test
```

## 构建安装包

```bash
# macOS DMG / Windows MSI+NSIS（自动检测平台；Linux 请用 npm run tauri build 自行构建）
npm run package
```

或手动构建：

```bash
npm run tauri build
```

## 数据存储

保险库文件位于系统应用数据目录（设置里可查看路径），文件名 `vault.enc`，内容为 AES-GCM 密文，不含任何明文。

## 开始使用

- 首次运行请设置 ≥8 位主密码
- 建议在「设置 → 紧急恢复码」中生成并妥善保管恢复码——主密码遗忘时可用其重置（重置后原加密数据无法解密，仅恢复访问权）
- 安装 Chrome 扩展「密语 · Cipher」以启用自动填充

## 第三方字体

- Logo「密」字形来自[開元小篆](https://github.com/frankslin/kaiyuan-small-seal-font)（《說文解字》公版影印本向量化），SIL OFL 1.1 授权。
- 应用打包字体 [LXGW Seal / 霞鹜篆书](https://github.com/lxgw/LxgwSeal) 同为 SIL OFL 1.1 授权，许可证全文见 [static/fonts/OFL.txt](static/fonts/OFL.txt)。

## 许可

MIT，详见 [LICENSE](LICENSE)。