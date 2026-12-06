//! 功能就绪度的 IPC 层：**只搬事实，不掺判断**。
//!
//! 与 `ipc::readiness` 同一条纪律：判断（哪块功能能用、缺什么、点哪）全在
//! `core::capability` 里且可单测，这里只负责把结果交给前端。

use crate::core::capability::CapabilityReport;
use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<Connection>;

/// 扫全部功能域的就绪度（只读）。
#[tauri::command]
pub fn capability_report(db: State<Db>) -> Result<CapabilityReport, String> {
    let guard = db.lock().map_err(|e| format!("数据库连接锁失败：{e}"))?;
    crate::core::capability::scan(&guard)
}
