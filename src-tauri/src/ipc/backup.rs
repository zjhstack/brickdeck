// T-DATA-10 IPC：导出 / 备份 / 恢复

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::backup::{
    self, BackupRequest, BackupResult, ExportRequest, ExportResult, RestoreRequest, RestoreResult,
};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn create_backup_cmd(db: State<Db>, req: BackupRequest) -> Result<BackupResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    backup::create_backup(&conn, req)
}

#[tauri::command]
pub fn list_backups_cmd(db: State<Db>) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    backup::list_backups(&conn)
}

#[tauri::command]
pub fn restore_backup_cmd(db: State<Db>, req: RestoreRequest) -> Result<RestoreResult, String> {
    // ① 锁内完成「校验 → 安全备份 → checkpoint → 覆盖文件」
    let plan = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        backup::restore_backup(&conn, req)?
    };

    // ② 旧连接的页面缓存指向的是已被覆盖的文件，必须整个换掉。
    //    赋值会让旧 Connection 在此 drop：SQLite 关闭时做最后一次 checkpoint，
    //    因为上面已经 TRUNCATE 过，此刻 -wal 里没有帧，不会污染新库。
    let fresh = backup::open_restored(&plan.db_path)?;
    {
        let mut guard = db.lock().map_err(|e| e.to_string())?;
        *guard = fresh;
    }

    // ③ 旧句柄已释放，现在可以清理残留的 -wal / -shm
    backup::remove_wal_sidecars(&plan.db_path);

    // ★ v4.135.0：初始化连接必须放在「旧连接已 drop + 残留 sidecar 已清理」之后。
    //   PRAGMA journal_mode = WAL 需要独占锁；以前放在 open_restored 里
    //   （旧连接还活着）会报 database is locked，让恢复 / 整机包导入假失败。
    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
            .map_err(|e| format!("初始化连接失败: {}", e))?;
    }

    // ④ 在新连接上补记恢复日志
    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        if let Err(e) = backup::log_restore(&conn, plan.backup_id, plan.safety_backup_id) {
            eprintln!("[backup] 写入恢复日志失败（不阻断）: {}", e);
        }
    }

    Ok(RestoreResult {
        success: true,
        safety_backup_id: plan.safety_backup_id,
        message: "恢复成功，数据已即时生效，无需重启".to_string(),
    })
}

#[tauri::command]
pub fn prune_backups_cmd(db: State<Db>, keep: i64) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    backup::prune_backups(&conn, keep)
}

#[tauri::command]
pub fn export_data_cmd(db: State<Db>, req: ExportRequest) -> Result<ExportResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    backup::export_data(&conn, req)
}

#[tauri::command]
pub fn import_calibrations_cmd(db: State<Db>, json: String) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    backup::import_calibrations(&conn, &json)
}

/// 导出校准值为可复制 JSON 文本（换机器/重装不丢经验值）
#[tauri::command]
pub fn export_calibrations_text_cmd(db: State<Db>) -> Result<String, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    backup::export_calibrations_text(&conn)
}

#[tauri::command]
pub fn data_stats_cmd(db: State<Db>) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    backup::stats(&conn)
}

// ══════════════ 整机迁移包（v4.135.0 · A5）══════════════
//
// 与 M7「换机包」的区别：M7 是前端把画廊/歌单字节打成 base64 JSON；
// 这里是 Rust 侧把整库快照 + 四类媒体目录按目录树复制到用户自选位置，
// 字节走 fs::copy 绝不过 IPC，并带 manifest 校验。不联网、不自动上传。

use crate::core::bundle::{
    self, BundleDirStat, BundleExportRequest, BundleExportResult, BundleImportRequest,
    BundleImportResult, BundleInspectResult,
};

#[tauri::command]
pub fn bundle_estimate_cmd() -> Vec<BundleDirStat> {
    bundle::bundle_estimate()
}

#[tauri::command]
pub fn export_bundle_cmd(
    db: State<Db>,
    req: BundleExportRequest,
) -> Result<BundleExportResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    bundle::export_bundle(&conn, req)
}

#[tauri::command]
pub fn inspect_bundle_cmd(path: String) -> Result<BundleInspectResult, String> {
    bundle::inspect_bundle(&path)
}

#[tauri::command]
pub fn import_bundle_cmd(
    db: State<Db>,
    req: BundleImportRequest,
) -> Result<BundleImportResult, String> {
    // ① 锁内完成「校验 → 安全备份 → checkpoint → 覆盖库文件 → 保留旧媒体目录」
    let plan = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        bundle::import_bundle(&conn, req)?
    };

    // ② 与 restore_backup_cmd 同口径：旧连接的页面缓存指向已被覆盖的文件，必须整个换掉
    let fresh = backup::open_restored(&plan.db_path)?;
    {
        let mut guard = db.lock().map_err(|e| e.to_string())?;
        *guard = fresh;
    }
    backup::remove_wal_sidecars(&plan.db_path);

    // ★ v4.135.0：初始化连接必须放在「旧连接已 drop + 残留 sidecar 已清理」之后。
    //   PRAGMA journal_mode = WAL 需要独占锁；以前放在 open_restored 里
    //   （旧连接还活着）会报 database is locked，让恢复 / 整机包导入假失败。
    {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
            .map_err(|e| format!("初始化连接失败: {}", e))?;
    }

    let mut message = "整机包导入成功，数据已即时生效，无需重启".to_string();
    if !plan.warnings.is_empty() {
        message.push_str(&format!(
            "；但有 {} 项媒体目录未完全恢复：{}",
            plan.warnings.len(),
            plan.warnings.join("；")
        ));
    }

    Ok(BundleImportResult {
        success: true,
        message,
        safety_backup_id: plan.safety_backup_id,
        renamed: plan.renamed,
        media: plan.media,
    })
}
