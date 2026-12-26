//! Tauri 命令注册入口：各命令子模块提供 `pub fn` 实现，此处统一注册给前端 `invoke`。
//! 仅做聚合，不承载业务逻辑；共享基础设施（AppState、持久化、审计等）仍在 lib.rs。

mod audit;
mod backup;
pub(crate) mod gate;
mod health;
pub(crate) mod keys;
mod offsite;
mod qr;
mod recovery;
mod settings;
mod sync;
mod unlock;
mod vault;

/// 全部 `#[tauri::command]` 的注册入口，供 `crate::run()` 的 `Builder.invoke_handler` 使用。
pub fn register_commands() -> Box<tauri::ipc::InvokeHandler<tauri::Wry>> {
    Box::new(tauri::generate_handler![
        unlock::has_vault,
        unlock::create_vault,
        unlock::unlock,
        unlock::unlock_status,
        unlock::lock,
        unlock::is_unlocked,
        // 生物验证不可用时的主密码回退：签发绑定单一动作的一次性授权令牌
        gate::request_sensitive_fallback,
        vault::list_entries,
        vault::list_entries_full,
        vault::duplicate_groups,
        vault::duplicate_siblings,
        vault::get_entry,
        vault::search_entries,
        vault::count_duplicate_groups,
        vault::copy_password,
        vault::reveal_password,
        vault::reveal_custom_field,
        vault::copy_custom_field,
        vault::copy_username,
        vault::copy_totp,
        vault::get_totp_secret_meta,
        vault::get_totp_code,
        health::health_report,
        vault::phish_check,
        vault::get_categories,
        vault::create_entry,
        vault::update_entry,
        vault::update_entries_password,
        vault::remove_category_refs,
        vault::delete_entry,
        vault::delete_entries,
        settings::generate_password,
        settings::generate_passphrase,
        settings::change_master_password,
        settings::get_settings,
        settings::set_settings,
        settings::set_clipboard_protect,
        #[cfg(not(target_os = "ios"))]
        backup::import_csv_file,
        #[cfg(not(target_os = "ios"))]
        backup::import_parse_file,
        #[cfg(not(target_os = "ios"))]
        backup::import_confirm,
        #[cfg(not(target_os = "ios"))]
        backup::export_csv_file,
        #[cfg(not(target_os = "ios"))]
        backup::export_json_file,
        #[cfg(not(target_os = "ios"))]
        backup::export_html_file,
        vault::get_vault_path,
        qr::totp_code,
        vault::entry_history,
        #[cfg(not(target_os = "ios"))]
        backup::export_encrypted_backup,
        #[cfg(not(target_os = "ios"))]
        backup::import_encrypted_backup,
        backup::import_encrypted_backup_bytes,
        unlock::hello_enabled,
        unlock::hello_verify,
        unlock::verify_master_password,
        unlock::hello_confirm_supported,
        unlock::notify_copied,
        unlock::backup_info,
        #[cfg(desktop)]
        unlock::autostart_enabled,
        #[cfg(desktop)]
        unlock::autostart_set,
        unlock::hello_setup,
        unlock::hello_unlock,
        unlock::unlock_mfa,
        unlock::hello_disable,
        vault::trash_list,
        vault::trash_restore,
        vault::trash_restore_many,
        vault::trash_purge,
        vault::trash_purge_all,
        vault::set_favorite,
        vault::touch_used,
        recovery::generate_recovery_codes,
        unlock::get_last_unlock,
        recovery::recovery_remaining,
        recovery::recovery_clear,
        recovery::recover_vault,
        backup::backup_hint,
        health::check_breaches,
        health::get_pwned_ids,
        backup::export_encrypted_backup_bytes,
        // NAS WebDAV 同步（spec 2026-08-27，plan Task 4）
        sync::sync_get_config,
        sync::sync_set_config,
        sync::sync_clear_cert,
        sync::sync_probe_cert,
        sync::sync_trust_cert,
        sync::sync_test,
        sync::sync_now,
        sync::sync_status,
        sync::sync_resolve_first,
        sync::sync_revalidate,
        sync::sync_ack_conflict,
        // 全库时间机器（spec 2026-08-28，plan Task 2）
        backup::snapshot_list,
        backup::snapshot_browse,
        backup::snapshot_check_conflict,
        backup::snapshot_restore_entry,
        backup::snapshot_create_manual,
        // SSH/GPG 密钥柜（spec 2026-08-28，plan Task 1 + Task 2 移除通道）
        keys::key_parse,
        keys::key_export_private,
        keys::key_remove,
        // 审计日志时间线（spec 2026-08-28，plan Task 1）
        audit::audit_timeline,
        // 异地备份（备份异地化 spec 2026-08-28，plan Task 1）
        offsite::offsite_get_config,
        offsite::offsite_set_config,
        offsite::offsite_test,
        offsite::offsite_push_now,
        offsite::offsite_status,
    ])
}
