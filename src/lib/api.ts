import { invoke } from "@tauri-apps/api/core";
import type { AuditEntryView, CustomField, Entry, HealthReport, KeyParseView, KeySecretView, OffsiteConfigView, OffsiteStatusView, PasswordRecord, Settings, SnapshotBrowseView, SnapshotMetaView, SyncActionView, SyncConfigView, SyncStatusView, UnlockStatus, PhishFinding, SafeEntry, TotpMeta, ImportPreview } from "./types";

export const api = {
  hasVault: () => invoke<boolean>("has_vault"),
  createVault: (masterPassword: string) => invoke<void>("create_vault", { masterPassword }),
  unlock: (masterPassword: string) => invoke<void>("unlock", { masterPassword }),
  /** MFA 双重验证解锁：主密码校验通过后弹生物识别 */
  unlockMfa: (masterPassword: string) => invoke<void>("unlock_mfa", { masterPassword }),
  unlockStatus: () => invoke<UnlockStatus>("unlock_status"),
  helloEnabled: () => invoke<boolean>("hello_enabled"),
  helloSetup: () => invoke<void>("hello_setup"),
  helloUnlock: () => invoke<void>("hello_unlock"),
  helloDisable: () => invoke<void>("hello_disable"),
  /** 敏感操作身份验证（生物识别：Windows Hello / Touch ID），失败抛错 */
  helloVerify: (message: string) => invoke<void>("hello_verify", { message }),
  /** V36：设备是否支持生物确认（不支持时 hello_confirm 开关禁用） */
  helloConfirmSupported: () => invoke<boolean>("hello_confirm_supported"),
  /** 验证主密码（用于敏感操作确认，不触发锁定计数） */
  verifyMasterPassword: (password: string) => invoke<void>("verify_master_password", { password }),
  /**
   * 主密码回退授权（敏感操作门兜底）：生物验证不可用/被取消后，用主密码换得
   * 绑定单一动作的一次性不透明令牌（60 秒内有效，成功消费即失效）。
   * 令牌仅随对应命令回传一次，绝不落日志/DOM/分析事件。
   */
  requestSensitiveFallback: (action: string, masterPassword: string) =>
    invoke<string>("request_sensitive_fallback", { action, masterPassword }),
  trashList: () => invoke<SafeEntry[]>("trash_list"),
  trashRestore: (id: string) => invoke<void>("trash_restore", { id }),
  /** 批量恢复（单次持久化） */
  restoreMany: (ids: string[]) => invoke<void>("trash_restore_many", { ids }),
  trashPurge: (id: string) => invoke<void>("trash_purge", { id }),
  trashPurgeAll: () => invoke<number>("trash_purge_all"),
  setFavorite: (id: string, favorite: boolean) => invoke<void>("set_favorite", { id, favorite }),
  /** 刷新条目最后使用时间（复制密码/TOTP 后调用，fire-and-forget） */
  touchUsed: (id: string) => invoke<void>("touch_used", { id }).catch(() => {}),
  /** 复制密码/TOTP 后的系统气泡提示（fire-and-forget） */
  notifyCopied: (what: string, clearSeconds: number) =>
    invoke<void>("notify_copied", { what, clearSeconds }).catch(() => {}),
  generateRecoveryCodes: () => invoke<string[]>("generate_recovery_codes"),
  recoveryRemaining: () => invoke<number>("recovery_remaining"),
  recoveryClear: () => invoke<void>("recovery_clear"),
  recoverVault: (recoveryCode: string, newPassword: string) =>
    invoke<void>("recover_vault", { recoveryCode, newPassword }),
  backupHint: () => invoke<boolean>("backup_hint"),
  lock: () => invoke<void>("lock"),
  isUnlocked: () => invoke<boolean>("is_unlocked"),
  /** 列表（脱敏 SafeEntry：密码/TOTP 均为掩码，V-20） */
  listEntries: () => invoke<SafeEntry[]>("list_entries"),
  /** 整库明文批量读取（健康报告强度分布等），走 get_entry 同款门（hello_confirm 时验证） */
  listEntriesFull: (fallbackToken?: string | null) => invoke<Entry[]>("list_entries_full", { fallbackToken }),
  /** 重复组（父级域名+用户名+密码 相同），服务端聚合，返回 SafeEntry 组 */
  duplicateGroups: () => invoke<SafeEntry[][]>("duplicate_groups"),
  /** 指定条目所在重复组的其余成员（SafeEntry） */
  duplicateSiblings: (id: string) => invoke<SafeEntry[]>("duplicate_siblings", { id }),
  getEntry: (id: string, fallbackToken?: string | null) => invoke<Entry>("get_entry", { id, fallbackToken }),
  searchEntries: (query: string) => invoke<SafeEntry[]>("search_entries", { query }),
  countDuplicateGroups: () => invoke<number>("count_duplicate_groups"),
  copyPassword: (id: string, fallbackToken?: string | null) => invoke<void>("copy_password", { id, fallbackToken }),
  revealPassword: (id: string, fallbackToken?: string | null) => invoke<string>("reveal_password", { id, fallbackToken }),
  /** V45：按需显示 password 型自定义字段明文（后端强制生物验证，每次） */
  revealCustomField: (id: string, label: string, fallbackToken?: string | null) =>
    invoke<string>("reveal_custom_field", { id, label, fallbackToken }),
  /** V45：复制 password 型自定义字段（后端强制生物验证 + 定时清除剪贴板） */
  copyCustomField: (id: string, label: string, fallbackToken?: string | null) =>
    invoke<void>("copy_custom_field", { id, label, fallbackToken }),
  copyUsername: (id: string) => invoke<void>("copy_username", { id }),
  copyTotp: (id: string) => invoke<string>("copy_totp", { id }),
  getTotpMeta: (id: string) => invoke<TotpMeta>("get_totp_secret_meta", { id }),
  /** 生成条目的 TOTP 验证码（仅返回，不落剪贴板，供卡片展示） */
  getTotpCode: (id: string) => invoke<string>("get_totp_code", { id }),
  getCategories: () => invoke<string[]>("get_categories"),
  removeCategoryRefs: (name: string) => invoke<void>("remove_category_refs", { name }),
  createEntry: (e: { entry_type: string; title: string; username: string; password: string; url: string; notes: string; categories: string[]; totp_secret: string | null; totp_algorithm?: string | null; totp_digits?: number | null; totp_period?: number | null; custom_fields: CustomField[]; key?: KeySecretView | KeyParseView | null }) =>
    invoke<Entry>("create_entry", e),
  updateEntry: (entry: Entry) => invoke<void>("update_entry", { entry }),
  /** 批量改密码（重复项联动）：各条目旧密码记入历史 */
  updateEntriesPassword: (ids: string[], password: string) => invoke<void>("update_entries_password", { ids, password }),
  deleteEntry: (id: string) => invoke<void>("delete_entry", { id }),
  /** 批量删除（软删除到垃圾箱，单次持久化） */
  deleteEntries: (ids: string[]) => invoke<void>("delete_entries", { ids }),
  generatePassword: (o: { length: number; useLower: boolean; useUpper: boolean; useDigits: boolean; useSymbols: boolean; excludeAmbiguous: boolean }) =>
    invoke<string>("generate_password", o),
  generatePassphrase: (words: number) => invoke<string>("generate_passphrase", { words }),
  /** 改主密码需先验证当前主密码（后端 V16 强制，失败计锁定退避）；生物不可用时带回退令牌重试 */
  changeMasterPassword: (currentPassword: string, newPassword: string, fallbackToken?: string | null) =>
    invoke<void>("change_master_password", { currentPassword, newPassword, fallbackToken }),
  getSettings: () => invoke<Settings>("get_settings"),
  /** 关闭安全防护方向的降级需验证；生物不可用时带回退令牌重试 */
  setSettings: (s: Settings, fallbackToken?: string | null) => invoke<void>("set_settings", { settings: s, fallbackToken }),
  /** 防剪贴板历史（Windows 注册表开关）；关闭方向需验证，生物不可用时带回退令牌 */
  setClipboardProtect: (on: boolean, fallbackToken?: string | null) =>
    invoke<void>("set_clipboard_protect", { on, fallbackToken }),
  importCsvFile: () => invoke<number>("import_csv_file"),
  /** 导入预览：选文件（csv/json）→ 解析 → 服务端缓存 → 返回非敏感预览行 */
  importParseFile: () => invoke<ImportPreview>("import_parse_file"),
  /** 确认导入：按行索引从服务端缓存落库 */
  importConfirm: (selected: number[]) => invoke<number>("import_confirm", { selected }),
  /** 明文导出（批量明文落盘）：每次强制验证；生物不可用时带回退令牌重试 */
  exportCsvFile: (fallbackToken?: string | null) => invoke<void>("export_csv_file", { fallbackToken }),
  exportJsonFile: (fallbackToken?: string | null) => invoke<void>("export_json_file", { fallbackToken }),
  exportHtmlFile: (fallbackToken?: string | null) => invoke<void>("export_html_file", { fallbackToken }),
  getVaultPath: () => invoke<string>("get_vault_path"),
  /** 自动备份信息：[备份目录, 已保留份数] */
  backupInfo: () => invoke<[string, number]>("backup_info"),
  /** 开机自启状态（Windows 注册表 Run / macOS LaunchAgent） */
  autostartEnabled: () => invoke<boolean>("autostart_enabled"),
  /** 设置开机自启；开发模式（未打包）下后端会拒绝并返回中文错误 */
  autostartSet: (on: boolean) => invoke<void>("autostart_set", { on }),
  totpCode: (secret: string, algorithm?: string | null, digits?: number | null, period?: number | null) =>
    invoke<string>("totp_code", { secret, algorithm, digits, period }),
  entryHistory: (id: string, fallbackToken?: string | null) =>
    invoke<PasswordRecord[]>("entry_history", { id, fallbackToken }),
  healthReport: () => invoke<HealthReport>("health_report"),
  /** 复制密码前检查单条目是否命中仿冒检测（命中返回告警，未命中返回 null） */
  phishCheck: (id: string) => invoke<PhishFinding | null>("phish_check", { id }),
  exportEncryptedBackup: () => invoke<string>("export_encrypted_backup"),
  exportEncryptedBackupBytes: () => invoke<number[]>("export_encrypted_backup_bytes"),
  importEncryptedBackup: (password: string) => invoke<number>("import_encrypted_backup", { password }),
  importEncryptedBackupBytes: (bytes: number[], password: string) =>
    invoke<number>("import_encrypted_backup_bytes", { bytes, password }),
  checkBreaches: () => invoke<[string[], number]>("check_breaches"),
  getPwnedIds: () => invoke<string[]>("get_pwned_ids"),
  // ── NAS WebDAV 同步（密码仅出向：后端绝不回传明文，读取只回 has_password）──
  /** 读取同步配置；锁定或未配置返回 null */
  syncGetConfig: () => invoke<SyncConfigView | null>("sync_get_config"),
  /** 保存配置；密码留空 = 保持原值（首次保存必须提供密码） */
  syncSetConfig: (url: string, username: string, password: string) =>
    invoke<void>("sync_set_config", { url, username, password }),
  /** 清除已信任的自签证书（回到系统 CA 校验） */
  syncClearCert: () => invoke<void>("sync_clear_cert"),
  /** TOFU:探测地址对端证书,返回 PEM+指纹(不落盘);确认后用 syncTrustCert 钉住 */
  syncProbeCert: (url: string) =>
    invoke<{ pem: string; fingerprint: string }>("sync_probe_cert", { url }),
  /** 一键信任已保存配置地址的 NAS 证书(写入 cert_pem 并钉指纹) */
  syncTrustCert: () => invoke<string>("sync_trust_cert"),
  /** 连接测试（不影响已保存配置）；Ok(null)=成功，Ok(文案)=失败原因；密码/证书留空复用已存值 */
  syncTest: (url: string, username: string, password: string, certPem: string) =>
    invoke<string | null>("sync_test", { url, username, password, certPem }),
  /** 立即同步一次（拉/推/冲突自动判定由引擎决定） */
  syncNow: () => invoke<SyncActionView>("sync_now"),
  /** 同步状态：configured/相位/上次同步时间/最近错误/冲突旗标 */
  syncStatus: () => invoke<SyncStatusView>("sync_status"),
  /** 解除 FirstSyncPending：adopt_remote = 备份本机后采用远程；use_local = 用本机覆盖远程 */
  syncResolveFirst: (choice: "adopt_remote" | "use_local") =>
    invoke<void>("sync_resolve_first", { choice }),
  /** 密钥不匹配暂停后的重验证（对齐主密码/修复凭据后手动触发） */
  syncRevalidate: () => invoke<void>("sync_revalidate"),
  /** 冲突横幅「知道了」：清除后端 conflict_flag（需解锁态），确认后横幅不再于下次启动复发 */
  syncAckConflict: () => invoke<void>("sync_ack_conflict"),
  // ── 异地备份（只上传当日密文快照；密码仅出向：后端绝不回传明文，读取只回 has_password）──
  /** 读取异地备份配置；锁定或未配置返回 null */
  offsiteGetConfig: () => invoke<OffsiteConfigView | null>("offsite_get_config"),
  /** 保存配置；密码留空 = 保持原值（首次保存必须提供）；certPem 不传 = 保持已存证书，传串 = 替换（空串 = 清除） */
  offsiteSetConfig: (url: string, username: string, password: string, certPem?: string | null) =>
    invoke<void>("offsite_set_config", { url, username, password, certPem }),
  /** 连接测试（不影响已保存配置）；密码/证书留空 = 复用已存值 */
  offsiteTest: (url: string, username: string, password: string, certPem: string) =>
    invoke<void>("offsite_test", { url, username, password, certPem }),
  /** 立即推送当日快照（同日重推幂等；当日快照缺失 → Ok 跳过） */
  offsitePushNow: () => invoke<void>("offsite_push_now"),
  /** 状态：configured/上次推送时间/最近错误（无网络，锁定态侧车照读） */
  offsiteStatus: () => invoke<OffsiteStatusView>("offsite_status"),
  // ── 全库时间机器（spec 2026-08-28；浏览纯只读，恢复是唯一写操作）──
  /** 快照列表（auto+manual 两池合并，逐项试解密出 readable 标记） */
  snapshotList: () => invoke<SnapshotMetaView[]>("snapshot_list"),
  /** 浏览快照：按需解密单份 → 日期标签 + 瘦身条目（无任何敏感字段） */
  snapshotBrowse: (name: string) => invoke<SnapshotBrowseView>("snapshot_browse", { name }),
  /** 冲突检测：当前库是否已有同 id 条目、username 是否一致（决定恢复走直接副本还是三选） */
  snapshotCheckConflict: (name: string, entryId: string) =>
    invoke<{ exists: boolean; same_username: boolean }>("snapshot_check_conflict", { name, entryId }),
  /** 单条恢复：replace=覆盖同 id 条目（记密码历史）；copy=新 uuid 存副本 */
  snapshotRestoreEntry: (name: string, entryId: string, mode: "replace" | "copy") =>
    invoke<{ action: "replaced" | "added" }>("snapshot_restore_entry", { name, entryId, mode }),
  /** 手动快照：立即把当前库存为 snapshot-manual-<ts>.enc，返回新快照文件名 */
  snapshotCreateManual: () => invoke<{ name: string }>("snapshot_create_manual"),
  // ── SSH/GPG 密钥柜（2026-08-28 Task 2）──
  /** 解析私钥文本（纯解析不落库）：返回视图含一次性 private_blob，仅在导入确认流内存中持有，绝不渲染 */
  keyParse: (text: string, passphrase?: string | null) =>
    invoke<KeyParseView>("key_parse", { text, passphrase }),
  /**
   * 导出条目私钥（后端唯一明文出口）：门控 + 系统保存对话框 + 0600 + 审计。
   * 对话框与 export_csv_file 同款后端 rfd 模式——前端不传路径、不持有明文。
   */
  keyExportPrivate: (id: string, fallbackToken?: string | null) =>
    invoke<void>("key_export_private", { entryId: id, fallbackToken }),
  /** 移除条目密钥材料（显式门控通道；与导出同级敏感：门 + 审计） */
  keyRemove: (id: string, fallbackToken?: string | null) =>
    invoke<void>("key_remove", { entryId: id, fallbackToken }),
  // ── 审计日志时间线（2026-08-28；只读，解锁态可用）──
  /** 读取审计时间线（最新优先）：类别由服务端下推（每页都是满额匹配行），
   *  limit 缺省 200；beforeTs 为游标（严格小于语义）= 上一页最后一条 ts */
  auditTimeline: (category?: string | null, limit?: number, beforeTs?: number | null) =>
    invoke<AuditEntryView[]>("audit_timeline", { category, limit, beforeTs }),
};
