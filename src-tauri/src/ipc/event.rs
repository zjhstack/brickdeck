// T-TASK-05 IPC：事件倒计时
// ⚠️ 只做查询与提醒。不得生成任何「每周X重置」的周期性假设。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::events::{self, Countdown};

type Db = Mutex<Connection>;

/// ★ v4.2.0：`game_id: Option<i64>`，`None` = 全部游戏。
///   与 `upcoming_countdowns` 的入参对齐 —— 同一页上的两个列表口径必须一致，
///   否则一个说"全部"一个只说单个游戏，界面上看不出来。
#[tauri::command]
pub fn list_events(db: State<Db>, game_id: Option<i64>) -> Result<Vec<Countdown>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    events::list_events(&conn, game_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn upcoming_countdowns(
    db: State<Db>,
    game_id: Option<i64>,
    limit: Option<usize>,
    include_passed: Option<bool>,
) -> Result<Vec<Countdown>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    events::upcoming(
        &conn,
        game_id,
        limit.unwrap_or(20),
        include_passed.unwrap_or(false),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clearance_alerts(db: State<Db>) -> Result<Vec<String>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    events::season_clearance_alerts(&conn).map_err(|e| e.to_string())
}
