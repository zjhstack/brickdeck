// 统一可配置「打卡栏」IPC 入口
//
// ⚠️ 只做本地台账的增删改查与记录，不向任何游戏发送输入、不读内存、不注入。
// 核心逻辑全部在 core::checkin_board（纯函数），本文件只做 State 解包与错误透传。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::checkin_board::{
    SaveFieldReq, SaveTaskReq, SubmitCheckinReq,
};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn get_checkin_board(db: State<Db>, game_id: Option<i64>) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::checkin_board::get_board(&conn, game_id)
}

#[tauri::command]
pub fn save_checkin_field(
    db: State<Db>,
    req: SaveFieldReq,
) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::checkin_board::save_field(&conn, &req)
}

#[tauri::command]
pub fn delete_checkin_field(
    db: State<Db>,
    id: i64,
    game_id: Option<i64>,
) -> Result<bool, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::checkin_board::delete_field(&conn, id, game_id)
}

#[tauri::command]
pub fn reorder_checkin_fields(
    db: State<Db>,
    game_id: Option<i64>,
    ids: Vec<i64>,
) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::checkin_board::reorder_fields(&conn, game_id, &ids)
}

#[tauri::command]
pub fn save_checkin_task(
    db: State<Db>,
    req: SaveTaskReq,
) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::checkin_board::save_task(&conn, &req)
}

#[tauri::command]
pub fn delete_checkin_task(
    db: State<Db>,
    id: i64,
    game_id: Option<i64>,
) -> Result<bool, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::checkin_board::delete_task(&conn, id, game_id)
}

#[tauri::command]
pub fn reorder_checkin_tasks(
    db: State<Db>,
    game_id: Option<i64>,
    ids: Vec<i64>,
) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::checkin_board::reorder_tasks(&conn, game_id, &ids)
}

#[tauri::command]
pub fn submit_checkin(
    db: State<Db>,
    req: SubmitCheckinReq,
) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::checkin_board::submit_checkin(&conn, &req)
}

#[tauri::command]
pub fn list_checkin_submissions(
    db: State<Db>,
    game_id: Option<i64>,
    limit: Option<i64>,
) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::checkin_board::list_submissions(&conn, game_id, limit)
}
