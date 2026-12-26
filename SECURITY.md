# 安全说明（SECURITY.md）

Cipher 是本地优先的密码管理器（Tauri 2 + Svelte + 可选浏览器扩展）。本文档描述其安全模型、已知边界与漏洞报告流程。

## 加密方案

- **存储加密**: AES-256-GCM（`aes-gcm` 0.10），每次保存由 `OsRng` 生成 16 字节随机 salt + 12 字节随机 nonce。
- **密钥派生**: Argon2id（v0x13），`m=64 MiB / t=3 / p=1`，输出 32 字节密钥。主密码只经此 KDF 派生，不落盘。
- **文件格式**: `PV1\0` 魔数 + 版本 + salt + nonce + ciphertext（见 `src-tauri/src/crypto.rs`）。
- **恢复码**: 恢复时生成 10 个一次性码（32 字符集 × 16 位，码空间 2^80），以 Argon2id 哈希存储（校验时兼容早期版本的 SHA-256 记录）。主密码遗忘时可凭任一未用码重置访问权：重置以新主密码写入一个空保险库，原加密数据不可恢复。恢复码是遗忘主密码后的唯一回退通道。
- **内存卫生**: 密钥、主密码及主要明文路径使用 `zeroize`/`Zeroizing` 擦除；密钥派生后立即 `zeroize()`。

## 网络行为

默认全离线，无遥测、无崩溃上报。以下外联仅在用户主动使用/配置时发生：

- **密码泄露检测**：Have I Been Pwned range API，k-anonymity——仅发送密码 SHA-1 哈希的前 5 个十六进制字符，绝不发送完整哈希或明文。
- **WebDAV 同步 / 异地备份**：仅连接用户自行配置的服务器，传输内容始终为加密数据；支持用户配置的代理。

## 安全边界与已知状态

- 历史内部审计确认的关键问题已在当前版本修复：前端用户数据改走文本插值（消除 `{@html}` 注入，仅内置白名单图标使用 `{@html}`）、Webview 配置严格 CSP、Tauri capability 白名单收窄命令权限、Native Messaging 通道校验对端进程（macOS `LOCAL_PEERCRED` / Linux `SO_PEERCRED` / Windows `GetNamedPipeClientProcessId`）、扩展填充前校验目标页域名、敏感文件显式 0600 权限、CSV 导出转义公式注入、改密命令的当前密码验证与强度门槛、恢复码命令的解锁校验与失败退避。
- 其余低风险项持续跟进。完整审计清单不随源码公开。
- 扩展自动填充按四层域名匹配，第 4 层退到注册域会跨同一注册域子域自动填充；github.io / vercel.app / netlify.app / cloudfront.net 等托管后缀坍缩到同一注册域，可能跨组织互填——此为设计接受的权衡（不引 PSL 库）。

## 漏洞报告

请通过 GitHub 私密漏洞报告提交：`https://github.com/codepoetica/cipher/security/advisories/new`。

请包含：受影响版本、复现步骤、影响描述。请勿在公开 Issue 中披露敏感细节；涉及主密码/保险库数据的漏洞请在私密渠道提交。

## 依赖与工具链

- Rust 依赖已锁定（`src-tauri/Cargo.lock`）；建议定期运行 `cargo audit`。
- npm 依赖以 `package-lock.json` 锁定，建议定期运行 `npm audit`。
