// T-DATA-11 IPC：异常值二次确认
//
// ⚠️ 只标记不丢弃，绝不静默删数据。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::outlier::{self, CheckRequest, OutlierCheck, RecordRequest, ResolveRequest};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn check_outlier(db: State<Db>, req: CheckRequest) -> Result<OutlierCheck, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    outlier::check(&conn, req).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn record_outlier(db: State<Db>, req: RecordRequest) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    outlier::record(&conn, req).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_outliers(
    db: State<Db>,
    game_id: Option<i64>,
) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    outlier::pending(&conn, game_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resolve_outlier(db: State<Db>, req: ResolveRequest) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    outlier::resolve(&conn, req).map_err(|e| e.to_string())
}
