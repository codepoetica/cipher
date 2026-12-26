//! 敏感文件安全写入：原子（tmp → fsync → rename）+ 0600 权限 + 父目录 0700。
//! Windows 上无 POSIX 权限位：文件所在目录（AppData 等）的默认 ACL 已按用户隔离，跳过 chmod。
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// 原子写 + 0600 + fsync。tmp 同目录保证 rename 原子；fsync 保证落盘后才可见。
/// 不触碰父目录权限，供导出到用户自选目录（保存对话框）等场景使用。
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    // V05：tmp 名带进程内唯一后缀——并发写同一目标时各自持有独立 tmp，
    // 不会被另一路写入 truncate 成半写交错；失败时清理 tmp 不留残件。
    let tmp = unique_tmp_path(path);
    let result = write_tmp_then_rename(path, &tmp, data);
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn unique_tmp_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_stem()
        .map(|s| s.to_os_string())
        .unwrap_or_else(|| "file".into());
    name.push(".");
    name.push(uuid::Uuid::new_v4().simple().to_string());
    name.push(".tmp");
    path.with_file_name(name)
}

fn write_tmp_then_rename(path: &Path, tmp: &Path, data: &[u8]) -> Result<(), String> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        opts.mode(0o600);
    }
    let mut f = opts
        .open(tmp)
        .map_err(|e| format!("创建临时文件失败: {e}"))?;
    f.write_all(data).map_err(|e| format!("写入失败: {e}"))?;
    f.sync_all().map_err(|e| format!("fsync 失败: {e}"))?;
    drop(f);
    std::fs::rename(tmp, path).map_err(|e| format!("重命名失败: {e}"))?;
    // F38：rename 后 fsync 父目录，保证目录项持久（断电不回到旧版本）；尽力而为
    if let Some(dir) = path.parent() {
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    Ok(())
}

/// 原子写 + 0600 + fsync，并对文件所在父目录做 0700 收紧（数据目录等敏感位置）。
pub fn write_atomic_secure(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        // 先收集「本次需要新建」的祖先目录链，仅对这些目录收紧到 0700——
        // 避免 chmod 到既有共享系统目录（如 ~/Library/Application Support）。
        // 目录已存在时至少把文件所在目录本身收紧到 0700。
        let mut new_dirs: Vec<&Path> = Vec::new();
        let mut cur = Some(dir);
        while let Some(d) = cur {
            if d.exists() {
                break;
            }
            new_dirs.push(d);
            cur = d.parent();
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("创建目录失败: {e}"))?;
        // Windows：目录默认 ACL 按用户隔离，无需 chmod
        #[cfg(unix)]
        if new_dirs.is_empty() {
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        #[cfg(unix)]
        for d in new_dirs {
            let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
        }
    }
    write_atomic(path, data)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_roundtrips_with_0600() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("export.bin");
        write_atomic(&p, b"hello").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"hello");
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "敏感文件必须 0600");
        // 覆盖写
        write_atomic(&p, b"world").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"world");
    }

    #[test]
    fn write_atomic_secure_roundtrips_with_0600() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("secret.bin");
        write_atomic_secure(&p, b"hello").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"hello");
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "敏感文件必须 0600");
        // 覆盖写
        write_atomic_secure(&p, b"world").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"world");
    }

    #[test]
    fn write_atomic_secure_creates_parent_0700() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join("deep").join("x.bin");
        write_atomic_secure(&p, b"x").unwrap();
        let mode = std::fs::metadata(dir.path().join("sub")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
    }

    #[test]
    fn write_atomic_concurrent_same_target_stays_intact() {
        // V05：多线程高频写同一目标，任一时刻目标必须是某次写入的完整内容，
        // 不出现两路写入在共享 tmp 上互相截断产生的交错半写。
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("vault.enc");
        write_atomic(&p, b"init").unwrap();
        const N_THREADS: usize = 8;
        const ROUNDS: usize = 50;
        const PAYLOAD_LEN: usize = 4096;
        let writers_done = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            // 读线程持续断言目标始终可读且长度为完整 payload（rename 原子替换），
            // 全部写者完成后自然退出
            for _ in 0..2 {
                let p = &p;
                let done = &writers_done;
                s.spawn(move || {
                    while done.load(std::sync::atomic::Ordering::SeqCst) < N_THREADS {
                        if let Ok(data) = std::fs::read(p) {
                            assert!(
                                data.len() == PAYLOAD_LEN || data == b"init".as_slice(),
                                "读到半写内容（{} 字节）",
                                data.len()
                            );
                        }
                    }
                });
            }
            for t in 0..N_THREADS {
                let p = &p;
                let done = &writers_done;
                s.spawn(move || {
                    let payload = vec![b'A' + t as u8; PAYLOAD_LEN];
                    for _ in 0..ROUNDS {
                        write_atomic(p, &payload).unwrap();
                    }
                    done.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                });
            }
        });
        let final_data = std::fs::read(&p).unwrap();
        assert_eq!(final_data.len(), PAYLOAD_LEN);
        let first = final_data[0];
        assert!(final_data.iter().all(|&b| b == first), "终态内容交错");
        // 成功路径的 tmp 均被 rename 消费，目录不残留
        let leftovers = tmp_files(dir.path());
        assert!(leftovers.is_empty(), "残留 tmp: {leftovers:?}");
    }

    #[test]
    fn write_atomic_failure_cleans_tmp() {
        // rename 失败（目标是目录）→ tmp 应被清理
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        std::fs::create_dir(&target).unwrap();
        assert!(write_atomic(&target, b"data").is_err());
        assert!(tmp_files(dir.path()).is_empty(), "失败后应清理 tmp");
    }

    fn tmp_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "tmp"))
            .collect()
    }
}
