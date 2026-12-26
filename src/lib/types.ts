export interface Entry {
  id: string;
  title: string;
  username: string;
  password: string;
  url: string;
  notes: string;
  /** 条目类型：""/login=登录、note=安全笔记、card=银行卡、identity=身份信息 */
  entry_type?: string;
  categories: string[];
  created_at: number;
  updated_at: number;
  totp_secret: string | null;
  /** TOTP 哈希算法（"SHA1"/"SHA256"/"SHA512"，缺省 = SHA1） */
  totp_algorithm?: string | null;
  /** TOTP 码位数（缺省 = 6） */
  totp_digits?: number | null;
  /** TOTP 步长秒数（缺省 = 30） */
  totp_period?: number | null;
  password_changed_at: number;
  password_history: PasswordRecord[];
  /** 最后使用时间（复制密码/TOTP 时刷新，0 = 从未使用过） */
  last_used_at: number;
  favorite: boolean;
  deleted_at: number | null;
  custom_fields: CustomField[];
  /** Passkey 公钥元数据台账（可选：旧库/未保存过则为空） */
  passkeys?: PasskeyRecord[];
  /** SSH/GPG 密钥：详情出口为元数据视图；导入确认保存时可携带解析视图（含一次性 blob） */
  key?: KeySecretView | KeyParseView | null;
}

export interface SafeEntry {
  id: string;
  title: string;
  username: string;
  url: string;
  notes: string;
  entry_type?: string;
  created_at: number;
  updated_at: number;
  last_used_at: number;
  password_changed_at: number;
  /** 垃圾箱条目的删除时间（非删除态为 null） */
  deleted_at: number | null;
  favorite: boolean;
  categories: string[];
  custom_fields: SafeCustomField[];
  passkeys: PasskeyRecord[];
  password_history: PasswordRecord[];
  /** 是否配置了 TOTP 密钥（仅布尔，不暴露密钥） */
  has_totp: boolean;
  /** SSH/GPG 密钥元数据视图（存在即视为「密钥」条目；结构上无 private_blob） */
  key?: KeySecretView | null;
}

// ── SSH/GPG 密钥柜（后端 vault.rs KeySafeView / keys.rs KeyParseView；2026-08-28 Task 2）──

/** 密钥元数据视图（后端 KeySafeView）：列表/详情出口，结构上无 private_blob 字段 */
export interface KeySecretView {
  /** "ssh"（OpenSSH，可解析）| "gpg"（PGP 块，暂不解析） */
  format: string;
  /** SSH 算法名（如 "ssh-ed25519"）；带口令未解析时为空串 */
  algo: string;
  /** "SHA256:..." 指纹；带口令未解析时为占位文案（「口令保护，未解析」） */
  fingerprint: string;
  /** OpenSSH 公钥单行文本（公开材料，「复制公钥」直用；gpg 为空串） */
  public_key: string;
  /** 密钥注释（生成时的 -C 标识） */
  comment: string;
}

/** key_parse 解析视图（后端 KeyParseView）：仅存在于「粘贴 → 解析 → 确认」导入流内存中，
 *  保存时随 Entry 一次性写库；private_blob 绝不渲染、绝不经列表/详情路径下发 */
export interface KeyParseView extends KeySecretView {
  /** base64(原始私钥文件字节)——导入与导出之间唯一载体，前端只透传不展示 */
  private_blob: string;
}

export interface SafeCustomField {
  label: string;
  value: string;
  field_type: string;
}

export interface TotpMeta {
  algorithm: string | null;
  digits: number | null;
  period: number | null;
}

export interface PasswordRecord {
  password: string;
  changed_at: number;
}

export interface PasskeyRecord {
  /** 凭据 ID（base64url，网站下发） */
  credential_id: string;
  /** 依赖方域名（如 example.com） */
  rp_id: string;
  /** 站点名称（可选） */
  rp_name?: string | null;
  /** 用户句柄（base64url） */
  user_handle: string;
  /** 凭据公钥（base64url COSE），非敏感 */
  public_key: string;
  created_at: number;
  last_used_at: number;
}

export interface CustomField {
  label: string;
  value: string;
  field_type: "text" | "password" | "url" | "totp";
}

export interface Settings {
  theme: string;
  auto_lock_minutes: number;
  clipboard_clear_seconds: number;
  categories: string[];
  password_rotation_days: number;
  compact_list: boolean;
  /** 显示密码前需生物识别确认（Windows Hello / Touch ID） */
  hello_confirm: boolean;
  /** 双重验证解锁：主密码 + 生物识别 */
  mfa_enabled: boolean;
  /** 防窥模式：窗口失焦自动隐藏密码 */
  privacy_blur: boolean;
  /** HIBP 泄露检测代理地址 */
  proxy_url: string;
  /** 防截屏：截图/录屏采集不到窗口内容 */
  capture_protect: boolean;
  /** 防剪贴板历史（Windows）：关闭系统剪贴板历史/云剪贴板 */
  clipboard_protect: boolean;
  /** 失焦自动锁定等待秒数（0 = 禁用） */
  blur_lock_seconds: number;
  /** 明暗模式单一真源（Vault Steel §11）：system/light/dark。 */
  appearance_mode: "system" | "light" | "dark";
  /** 窗口玻璃(macOS vibrancy):透出桌面 */
  window_vibrancy: boolean;
  game_behavior?: boolean;
}

export interface UnlockStatus {
  failed_attempts: number;
  remaining_seconds: number;
  remaining_attempts: number;
}

// ── NAS WebDAV 同步（后端 sync 命令视图，字段与 Rust 侧 snake_case 保持一致）──

/** 同步相位（Rust SyncPhase 的 snake_case 序列化） */
export type SyncPhase = "normal" | "first_sync_pending" | "paused_key_mismatch";

/** `sync_get_config` 返回：绝不回传密码明文，仅 `has_password` 布尔 */
export interface SyncConfigView {
  url: string;
  username: string;
  has_password: boolean;
  /** 已钉住证书的 SHA-256 指纹（未导入证书时为 null） */
  pinned_cert_sha256: string | null;
}

/** `sync_now` 返回：action ∈ "push" | "pull" | "noop" | "conflict" */
export interface SyncActionView {
  action: string;
  /** 仅冲突时携带本机备份文件名（非秘密，供用户找回旧版本） */
  note: string | null;
}

/** `sync_status` 返回；锁定态 configured 恒 false */
export interface SyncStatusView {
  /** 仅在已解锁且已配置同步时为 true */
  configured: boolean;
  phase: SyncPhase;
  /** 上次同步成功时间（秒级时间戳，0 = 从未同步） */
  last_sync_at: number;
  last_error: string | null;
  conflict_flag: boolean;
  /** 远端文件字节数：仅 first_sync_pending 确认时需要，其余相位恒 null */
  remote_size: number | null;
}

// ── 异地备份（后端 commands/offsite.rs 视图；字段按 Rust 侧 snake_case 原样序列化）──

/** `offsite_get_config` 返回：绝不回传密码明文，仅 `has_password` 布尔 */
export interface OffsiteConfigView {
  url: string;
  username: string;
  has_password: boolean;
  /** 已钉住证书的 SHA-256 指纹（未导入证书时为 null） */
  pinned_cert_sha256: string | null;
}

/** `offsite_status` 返回；锁定态 configured 恒 false（侧车时间/错误照常返回） */
export interface OffsiteStatusView {
  /** 仅在已解锁且已配置异地备份时为 true */
  configured: boolean;
  /** 上次推送成功时间（秒级时间戳，0 = 从未推送） */
  last_push_at: number;
  last_error: string | null;
}

// ── 全库时间机器（后端 snapshot_* 命令视图；返回字段按 Rust 侧原样 snake_case 序列化）──

/** `snapshot_list` 条目：快照元信息 + 试解密可读标记（readable=false 灰条禁用） */
export interface SnapshotMetaView {
  name: string;
  /** 快照来源池："auto" | "manual" */
  kind: string;
  /** 文件修改时间（unix 秒） */
  mtime: number;
  /** 文件字节数 */
  size: number;
  /** 当前主密码能否解密该快照（主密码已更换/文件损坏则为 false） */
  readable: boolean;
}

/** `snapshot_browse` 条目：瘦身视图——结构上不含密码/备注/TOTP/自定义字段/密码历史 */
export interface SnapshotEntryView {
  id: string;
  title: string;
  username: string;
  /** 主分类（首分类，可能为空串） */
  category: string;
  updated_at: number;
}

/** `snapshot_browse` 返回：日期标签 + 瘦身条目 */
export interface SnapshotBrowseView {
  /** auto 池「YYYY-MM-DD」/ manual 池「YYYY-MM-DD HH:MM」（后端 Rust 字段 date_label 原样） */
  date_label: string;
  entries: SnapshotEntryView[];
}

// ── 审计日志时间线（后端 commands/audit.rs AuditEntryView；字段按 Rust 侧 snake_case 原样）──

/** `audit_timeline` 行视图：`ts` 为 Unix 秒；`category` 由后端按 action 归类（前端不自判） */
export interface AuditEntryView {
  /** 事件时间（unix 秒） */
  ts: number;
  /** 审计动作名（如 "unlock"、"export_csv"；未知动作前端显示原文） */
  action: string;
  /** 类别："session" | "export" | "gate" | "failed" | "misc" */
  category: string;
  /** 事件详情（后端写入时的中文说明，不含敏感内容） */
  detail: string;
}

// ── 主界面内容页视图（MainView 状态机；MainContent 经 $bindable 共享）──

/** 内容页视图（单一事实源）：与弹层布尔（settings/help/health/merge/timeMachine）分层 */
export type View = "vault" | "recent" | "trash" | "categories" | "stats" | "reused";

export type WeakReason = "too_short" | "in_common_list" | "all_digits" | "all_lowercase";
export interface WeakIssue {
  id: string;
  reason: WeakReason;
}
export type PhishKind = "homoglyph" | "typo" | "subdomain_squat";

export interface PhishFinding {
  entry_id: string;
  url: string;
  trusted: string;
  kind: PhishKind;
}

export const PHISH_KIND_TEXT: Record<PhishKind, string> = {
  homoglyph: "同形字符",
  typo: "近似拼写",
  subdomain_squat: "子域托造",
};

export interface HealthReport {
  weak: WeakIssue[];
  reused: string[][];
  expired: string[];
  /** 相似密码组（编辑距离 ≤1），每组条目 id */
  similar: string[][];
  /** 冷门条目（180 天以上未使用） */
  stale: string[];
  /** HIBP 泄露检查结果（pwned 密码的条目 id） */
  pwned: string[];
  /** 整体健康评分（0-100） */
  score: number;
  /** 未启用两步验证的登录条目 id（advisory，不扣分） */
  no2fa: string[];
  /** 疑似仿冒域名条目（纯本地检测） */
  phishing: PhishFinding[];
  /** HTTP 明文站点登录条目 id（http:// 且非本机地址） */
  insecure_http: string[];
}

// ── 导入预览（import_parse_file / import_confirm）──

/** 预览行：非敏感字段（密码明文留在服务端缓存，不跨 IPC 传输） */
export interface ImportPreviewRow {
  title: string;
  username: string;
  url: string;
  category: string;
}

export interface ImportPreview {
  total: number;
  rows: ImportPreviewRow[];
}
