// T-SCHED-01 IPC：多角色日程排程
// ⚠️ 只输出「排班建议」，不产生任何游戏操作。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::schedule::{self, CharacterProfile, ScheduleItem, ScheduleRequest};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn build_schedule(
    db: State<Db>,
    req: ScheduleRequest,
    profiles: Option<Vec<CharacterProfile>>,
) -> Result<Vec<ScheduleItem>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    schedule::build_schedule(&conn, req, profiles.unwrap_or_default()).map_err(|e| e.to_string())
}
