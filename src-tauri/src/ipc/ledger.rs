// v3 Phase1 残余：账本快照 IPC 命令
use std::sync::Mutex;
use rusqlite::Connection;
use crate::core::ledger::{LedgerCompare, LedgerSnapshot};
use tauri::State;

type Db = Mutex<Connection>;

#[tauri::command]
pub fn ledger_snapshot(db: State<Db>, game_id: i64) -> Result<LedgerSnapshot, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::ledger::ledger_snapshot(&conn, game_id)
}

#[tauri::command]
pub fn ledger_compare(db: State<Db>, game_id: i64, days: Option<i64>) -> Result<LedgerCompare, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::ledger::ledger_compare(&conn, game_id, days.unwrap_or(30))
}

/// ★ v4.67.0：「按数量 × 单价」收益录入请求
#[derive(Debug, Clone, serde::Deserialize)]
pub struct PostQtyReq {
    pub account_id: i64,
    /// YYYY-MM-DD（本地日期，与 account_health_daily.date 同口径）
    pub date: String,
    pub rows: Vec<crate::core::earnings::QtyRow>,
}

/// ★ v4.67.0：按「物品 × 数量」录一笔当日收益。
///
/// 口径与打卡产出那一路**完全一致**（`earnings::price_qty_rows`）：
///   数量 × 物价台账单价 → 游戏币总额 → 套基准通货汇率 → 净到手（分）
///
/// ⚠️ 只要有一行折不出钱（缺单价 / 缺汇率），**整批不落库**并原样返回原因 ——
///   写一半会让当日收益变成一个"说不清怎么来的"数字，比不写更难查。
#[tauri::command]
pub fn post_qty_earning(db: State<Db>, req: PostQtyReq) -> Result<crate::core::earnings::QtyEarningResult, String> {
    let mut conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::earnings::add_qty_revenue(&mut conn, req.account_id, &req.date, &req.rows)
        .map_err(|e| e.to_string())
}

/// ★ v4.67.0：清零某账号某日的「按数量录入」收益（撤销用）。
#[tauri::command]
pub fn clear_qty_earning(db: State<Db>, account_id: i64, date: String) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::earnings::clear_qty_revenue(&conn, account_id, &date).map_err(|e| e.to_string())
}

/// ★ v4.67.0：只算不写 —— 让界面在入账前就看到「数量 × 单价 = 多少钱」，
///   以及哪一项因为缺单价 / 缺汇率折不出来（返回 reason，不返回 0）。
#[tauri::command]
pub fn preview_qty_earning(
    db: State<Db>,
    game_id: i64,
    rows: Vec<crate::core::earnings::QtyRow>,
) -> Result<Vec<crate::core::earnings::QtyLine>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::earnings::price_qty_rows(&conn, game_id, &rows).map_err(|e| e.to_string())
}

/// ★ v4.67.0：某账号某日「按数量录入」的累计金额（分）
#[tauri::command]
pub fn get_qty_earning(db: State<Db>, account_id: i64, date: String) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::earnings::current_qty_revenue(&conn, account_id, &date)
        .map_err(|e| e.to_string())
}

/// ★ v4.72.0：按物品统计「按数量录入」的累计数量与价值。
///
/// 回答的是「我这一共挖到几个天级挖宝材料、折合多少钱」——
/// v4.67.0 只把折成的钱累加进 qty_revenue_cents、丢掉了原始数量，答不上来；
/// 0039 明细表补上原始记录后由这里汇总。
///
/// `days = None` → 全部时间；`Some(n)` → 最近 n 天。作用域是该游戏全部账号。
/// ⚠️ v4.72.0 之前录入的没有明细、补不回来 —— 统计只覆盖有明细的日期。
#[tauri::command]
pub fn qty_item_stats(
    db: State<Db>,
    game_id: i64,
    days: Option<i64>,
) -> Result<Vec<crate::core::earnings::QtyItemStat>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::earnings::qty_item_stats(&conn, game_id, days).map_err(|e| e.to_string())
}

/// ★ v4.72.0：某账号某日「按数量录入」的明细行（这笔钱是哪些物品凑的）。
#[tauri::command]
pub fn list_qty_earning_lines(
    db: State<Db>,
    account_id: i64,
    date: String,
) -> Result<Vec<crate::core::earnings::QtyDayLine>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::earnings::list_qty_lines(&conn, account_id, &date).map_err(|e| e.to_string())
}
