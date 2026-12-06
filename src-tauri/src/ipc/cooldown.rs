// 角色冷却 / 次数追踪 IPC
//
// ⚠️ 只做台账的增删改查。不得出现任何游戏探测类命令。

use crate::core::cooldown;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<rusqlite::Connection>;

/// 列出冷却项。character_id <= 0 列全部；onlyActive = true 只列未用完的。
#[tauri::command]
pub fn list_cooldowns(
    db: State<Db>,
    character_id: i64,
    only_active: bool,
) -> Result<Vec<cooldown::CooldownRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cooldown::list_cooldowns(&conn, character_id, only_active)
}

#[tauri::command]
pub fn upsert_cooldown(db: State<Db>, req: cooldown::UpsertCooldown) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cooldown::upsert_cooldown(&conn, &req)
}

/// 消耗 / 回填。delta 为正 = 消耗，为负 = 撤销。
#[tauri::command]
pub fn bump_cooldown(db: State<Db>, id: i64, delta: i64) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cooldown::bump_cooldown(&conn, id, delta)
}

#[tauri::command]
pub fn delete_cooldown(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cooldown::delete_cooldown(&conn, id)
}

/// 手动重置某角色（或全部）的已用次数
#[tauri::command]
pub fn reset_cooldowns(db: State<Db>, character_id: i64) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cooldown::reset_cooldowns(&conn, character_id)
}
