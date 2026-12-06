// M-A0 IPC：数据冲突复核
// ⚠️ 只做查询与记录决策，绝不修改用户的任务模板数据。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::data_conflict::{self, ConflictRecord, ResolveRequest};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn list_data_conflicts(db: State<Db>) -> Result<Vec<ConflictRecord>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    data_conflict::list_conflicts(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resolve_data_conflict(db: State<Db>, req: ResolveRequest) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    // 校验 resolution 取值，避免脏数据进库
    match req.resolution.as_str() {
        "keep" | "adopt" | "pending" => {}
        other => return Err(format!("非法的 resolution：{other}（应为 keep/adopt/pending）")),
    }
    data_conflict::resolve_conflict(&conn, req).map_err(|e| e.to_string())
}
