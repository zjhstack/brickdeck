// T-CORE-13 IPC：版本 / 更新弹窗 / 开发日志

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

// ★ v4.2.0：`RegisterVersion` 不再从这里 import —— 用它的 `register_version_cmd` 已删除。
use crate::core::version::{self, DevLogEntry, UpdateNotice};

type Db = Mutex<Connection>;

/// ★ 启动时调用：返回更新说明（无则 null）
#[tauri::command]
pub fn check_update_notice(db: State<Db>) -> Result<Option<UpdateNotice>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    version::check_launch(&conn).map_err(|e| e.to_string())
}

/// ★ 弹窗关闭后调用：标记已读，否则下次启动还会弹
#[tauri::command]
pub fn mark_update_seen(db: State<Db>, version: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    version::mark_seen(&conn, &version).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_version_history(db: State<Db>) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    version::version_history(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_devlog(db: State<Db>, module: Option<String>) -> Result<Vec<DevLogEntry>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    version::devlog(&conn, module.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_devlog_summary(db: State<Db>) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    version::devlog_summary(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_devlog_todos(db: State<Db>) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    version::todos(&conn).map_err(|e| e.to_string())
}

/// 当前版本（前端常量兜底）
#[tauri::command]
pub fn current_version() -> serde_json::Value {
    serde_json::json!({
        "version": version::CURRENT_VERSION,
        "channel": version::CURRENT_CHANNEL,
    })
}

/// ★ v4.2.0：原来的 `register_version_cmd` 已删除 —— 它注册了却**没有任何调用方**
///   （注释写着"发版脚本用"，而 `scripts/` 下没有这样的脚本）。
///   发版走四条文件线：`VERSION` / `core::version::CURRENT_VERSION` /
///   `CHANGELOG.md` / `scripts/seed_version.sql`，由 `verify_release.cjs` 校验一致性。
///   `core::version::register_version` 仍在（带 SemVer 校验与 upsert），
///   要做"手动登记版本"的界面时再包一次命令。

/// ★ 启动状态：数据库是否降级 + 启动日志全文
///
/// 界面据此显示红色警告条。上一版"窗口一闪就没"的教训：
/// 出错时必须让用户【看见】，而不是静默退出。
#[tauri::command]
pub fn boot_status() -> serde_json::Value {
    serde_json::json!({
        "degraded": crate::core::boot::is_degraded(),
        // ★ v4.17.0（P0-2）：副实例标识。true = 已经有一个 BrickDeck 在跑，
        //   界面据此提示"建议只保留一个窗口"，而不是什么都不说。
        "secondary": crate::core::instance::is_secondary(),
        "log": crate::core::boot::boot_log_text(),
        "log_path": crate::core::boot::log_path()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
    })
}
