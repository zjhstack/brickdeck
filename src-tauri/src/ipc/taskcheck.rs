// 通用任务打卡栏 IPC 入口（纯本地台账）
// 全部为同步命令：Tauri 自动派到阻塞线程池；短锁只包住 DB 操作，不联网。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::task_check::SaveItemReq;

type Db = Mutex<Connection>;

#[tauri::command]
pub fn task_check_board(db: State<Db>, days: Option<i64>) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::task_check::board(&conn, days.unwrap_or(7))
}

#[tauri::command]
pub fn task_check_save(db: State<Db>, req: SaveItemReq) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::task_check::save_item(&conn, &req)
}

#[tauri::command]
pub fn task_check_delete(db: State<Db>, id: i64) -> Result<bool, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::task_check::delete_item(&conn, id)
}

#[tauri::command]
pub fn task_check_reorder(db: State<Db>, ids: Vec<i64>) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::task_check::reorder_items(&conn, &ids)
}

#[tauri::command]
pub fn task_check_toggle(db: State<Db>, item_id: i64, day: String, done: bool) -> Result<bool, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::task_check::set_check(&conn, item_id, &day, done)
}
