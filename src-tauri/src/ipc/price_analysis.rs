// v3 Phase1 残余：跨区比价 + 涨跌告警 IPC 命令
use std::sync::Mutex;
use rusqlite::Connection;
use crate::core::price_analysis::{CrossRow, PriceAlert, PriceAlertBasis};
use tauri::State;

type Db = Mutex<Connection>;

#[tauri::command]
pub fn cross_region_prices(db: State<Db>, game_id: i64) -> Result<Vec<CrossRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::price_analysis::cross_region_prices(&conn, game_id)
}

#[tauri::command]
pub fn price_alerts(db: State<Db>, game_id: i64, threshold_pct: Option<i64>) -> Result<Vec<PriceAlert>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::price_analysis::price_alerts(&conn, game_id, threshold_pct.unwrap_or(10))
}

/// ★ v4.45.0：告警能不能算的判据（`price_alerts` 返回空数组时分不清是
///   "没得比"还是"没波动"，见 `core/price_analysis.rs::PriceAlertBasis` 注释）。
#[tauri::command]
pub fn price_alert_basis(db: State<Db>, game_id: i64) -> Result<PriceAlertBasis, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::price_analysis::price_alert_basis(&conn, game_id)
}
