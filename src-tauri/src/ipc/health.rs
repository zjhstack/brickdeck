// T-HEALTH-01 IPC：账号健康度看板
// ⚠️ 只基于本地已记录数据统计，不做任何游戏探测。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::health::{self, AccountHealth, CheckinCalendar, UpsertHealth};
use crate::core::reconcile_audit::{self as audit_core, FixItem, FixReport, ReconcileAudit};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn scan_health(db: State<Db>, today: String) -> Result<Vec<AccountHealth>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    health::scan_all(&conn, &today).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_health(db: State<Db>, req: UpsertHealth) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    health::upsert_health(&conn, req).map_err(|e| e.to_string())
}

/// 一段日期内的每日收益合计（一次查询，避免前端按天循环调用 scan_health）
#[tauri::command]
pub fn revenue_history(
    db: State<Db>,
    from_date: String,
    to_date: String,
    game_id: Option<i64>,
) -> Result<Vec<(String, i64, i64)>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    health::revenue_by_date(&conn, &from_date, &to_date, game_id).map_err(|e| e.to_string())
}

/// ★ v4.20.0 收益录入闭环：显式重算某账号某天的收益唯一真源
///   （手工录入 + 当天所有场次收益之和）。
///
/// 用途：用户在「收益补录」面板点「从场次汇总」，把已计时的场次收益
///   重新拉回 account_health_daily，无需改动手工录入部分、不丢数据。
///   纯重算、幂等；只读命令之外的唯一副作用是刷新 revenue_cents 这一个派生值。
#[tauri::command]
pub fn reconcile_revenue(db: State<Db>, account_id: i64, date: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    health::reconcile_daily_revenue(&conn, account_id, &date).map_err(|e| e.to_string())
}

/// ★ v4.122.0 日收益对账中心 —— 扫描（**纯只读**）
///
/// 扫最近 `days` 天里「有打卡」的 (账号, 日期)，逐个判定：快照缺失 / 快照旧值 /
/// 缺汇率 / 打卡没带产出 / 产出没单价。没打卡的日子**不扫**（那是真实的 0，不是缺口）。
#[tauri::command]
pub fn reconcile_audit(
    db: State<Db>,
    game_id: Option<i64>,
    days: i64,
) -> Result<ReconcileAudit, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audit_core::audit_daily_revenue(&conn, game_id, days)
}

/// ★ v4.122.0 日收益对账中心 —— 批量重算（**唯一写点**）
///
/// 逐条调 `health::reconcile_daily_revenue`（日收益唯一真源），
/// **绝不自己 UPDATE `revenue_cents`** —— 多处分头写会覆盖掉用户手工录入的钱。
/// 单条失败不中断整批，失败原因逐条带回。
#[tauri::command]
pub fn reconcile_fix(db: State<Db>, items: Vec<FixItem>) -> Result<FixReport, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audit_core::fix_daily_revenue(&conn, &items)
}

/// ★ v4.120.0 打卡完成日历 + 连击（基于 task_completions，只读、不碰游戏数据）
///
/// 返回展示窗口内的每日打卡次数 + 当前连击 / 最长连击。
/// 区间为空时 `days` 为空、连击为 0 —— 不编造任何"今天 0 次"的绿格。
#[tauri::command]
pub fn checkin_calendar(
    db: State<Db>,
    from_date: String,
    to_date: String,
    game_id: Option<i64>,
) -> Result<CheckinCalendar, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    health::checkin_calendar(&conn, &from_date, &to_date, game_id).map_err(|e| e.to_string())
}
