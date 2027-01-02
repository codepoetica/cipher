# 安全说明（SECURITY.md）

Cipher 是本地优先的密码管理器（Tauri 2 + Svelte + 可选浏览器扩展）。本文档描述其安全模型、已知边界与漏洞报告流程。

## 加密方案

- **存储加密**: AES-256-GCM（`aes-gcm` 0.10），每次保存由 `OsRng` 生成 16 字节随机 salt + 12 字节随机 nonce。
- **密钥派生**: Argon2id（v0x13），`m=64 MiB / t=3 / p=1`，输出 32 字节密钥。主密码只经此 KDF 派生，不落盘。
- **文件格式**: `PV1\0` 魔数 + 版本 + salt + nonce + ciphertext（见 `src-tauri/src/crypto.rs`）。
- **恢复码**: 恢复时生成 10 个一次性码（32 字符集 × 16 位，码空间 2^80），当前以 SHA-256 哈希存储；遗留密码重加密需输入任一未用码。恢复码是遗忘主密码后的唯一回退通道。
- **内存卫生**: 密钥、主密码及主要明文路径使用 `zeroize`/`Zeroizing` 擦除；密钥派生后立即 `zeroize()`。个别导出/错误路径的明文缓冲在审计中已确认并列入修复（见下文审计报告）。

## 安全边界与已知状态

本项目于 2026-08-09 完成一轮全面自审（6 个攻击面 + 工具扫描 + 对抗复验），确认发现 37 条（1 Critical / 3 High / 9 Medium / 24 Low）。**截至审计时点**，以下为已知待修复状态（阶段 2 逐条修复中）：

- 前端 `{@html}` 渲染用户可控标题存在存储型 XSS 风险（Critical，`EntryCard.svelte`）。
- Webview 未配置 CSP（`"csp": null`）。
- 浏览器扩展的本地 socket 通道无对端认证；弹窗填充不校验目标页域名。
- 部分敏感文件权限依赖 umask（默认 0644），非显式 0600。
- 若干命令缺服务端参数/强度/鉴权校验。
- 扩展自动填充按四层域名匹配，第 4 层退到注册域会跨同一注册域子域自动填充；github.io / vercel.app / netlify.app / cloudfront.net 等托管后缀坍缩到同一注册域，可能跨组织互填——此为设计接受的权衡（不引 PSL 库，spec 已批准）。

完整清单（含每条 file:line、利用场景、修复建议）见
[`docs/superpowers/audit/2026-08-09-security-audit-findings.md`](docs/superpowers/audit/2026-08-09-security-audit-findings.md)。

## 漏洞报告

发现安全问题时请通过以下渠道报告（**待维护者填写**）：

- 安全邮箱: `security@example.com`（占位，请替换）
- 或私密 Issue: `https://github.com/your-org/cipher/security/advisories`（占位，请替换）

请包含：受影响版本、复现步骤、影响描述。请勿在公开 Issue 中披露敏感细节；涉及主密码/保险库数据的漏洞请在私密渠道提交。

## 依赖与工具链

- Rust 依赖已锁定（`src-tauri/Cargo.lock`）；`cargo audit` 建议在阶段 2 网络可用时补跑（审计期间 RustSec 库拉取超时降级跳过）。
- npm 依赖审计发现 2 项 dev（构建期）依赖公告（nanoid/cookie），不进入发布产物，计划随版本升级清理。
