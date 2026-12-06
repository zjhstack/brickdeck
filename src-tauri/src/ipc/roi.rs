// v3 Phase1 残余：ROI / 盈亏平衡 IPC 命令
use std::sync::Mutex;
use rusqlite::Connection;
use crate::core::roi::RoiReport;
use tauri::State;

type Db = Mutex<Connection>;

#[tauri::command]
pub fn roi_report(
    db: State<Db>,
    game_id: i64,
    period: Option<String>,
) -> Result<RoiReport, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::roi::roi_report(&conn, game_id, &period.unwrap_or_else(|| "30d".into()))
}

#[tauri::command]
pub fn set_roi_baseline(db: State<Db>, account_id: i64, base_cents: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::roi::set_baseline(&conn, account_id, base_cents)
}
