// 搬砖图鉴 IPC（v4.90.0）

use std::sync::Mutex;

use rusqlite::Connection;
use tauri::State;

use crate::core::brick::{self, BrickProfile, UpsertProfileReq};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn list_brick_profiles(db: State<Db>) -> Result<Vec<BrickProfile>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    brick::list_profiles(&conn)
}

#[tauri::command]
pub fn get_brick_profile(db: State<Db>, game_id: i64) -> Result<Option<BrickProfile>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    brick::get_profile(&conn, game_id)
}

#[tauri::command]
pub fn upsert_brick_profile(db: State<Db>, req: UpsertProfileReq) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    brick::upsert_profile(&conn, req)
}

#[tauri::command]
pub fn delete_brick_profile(db: State<Db>, game_id: i64) -> Result<bool, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    brick::delete_profile(&conn, game_id)
}

#[tauri::command]
pub fn brick_profile_stats(db: State<Db>) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    brick::stats(&conn)
}
