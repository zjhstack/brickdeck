// v3.2.0：净收益曲线 / 回本曲线 IPC
//
// ⚠️ 只读命令（纯 SELECT）：读收益序列与成本口径，不做任何写入。
use std::sync::Mutex;

use rusqlite::Connection;
use tauri::State;

use crate::core::period_compare::PeriodCompare;
use crate::core::trend::{CompletionTrend, NetTrend};

type Db = Mutex<Connection>;

/// 净收益与回本趋势
///
/// - `game_id`：`None` = 全部游戏
/// - `days`：窗口天数（7 / 30 / 90）；`<= 0` = 全部历史
#[tauri::command]
pub fn net_trend(
    db: State<Db>,
    game_id: Option<i64>,
    days: Option<i64>,
) -> Result<NetTrend, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::trend::net_trend(&conn, game_id, days.unwrap_or(30))
}

/// 近 N 天任务完成率趋势（柱状图后端）
///
/// - `game_id`：`None` = 全部游戏
/// - `days`：窗口天数；默认 7
#[tauri::command]
pub fn completion_trend(
    db: State<Db>,
    game_id: Option<i64>,
    days: Option<i64>,
) -> Result<CompletionTrend, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::trend::completion_trend(&conn, game_id, days.unwrap_or(7))
}

/// ★ v4.121.0：周 / 月环比对比（本周 vs 上周、本月 vs 上月）。
///
/// 与 `ledger_compare`（**滚动 N 天**、只覆盖收益/成本/时长、`game_id` 必填）分工不同：
/// 本命令是**日历对齐**的周/月，覆盖 **完成率**，且 `game_id` 可为 None（全部游戏）。
/// 二者刻意并存，别互相替换 —— 详见 `core/period_compare.rs` 模块头的对照表。
///
/// - `game_id`：`None` = 全部游戏
/// - `unit`：`"week"` | `"month"`；其它值**明确报错**，不猜、不静默回退
#[tauri::command]
pub fn period_compare(
    db: State<Db>,
    game_id: Option<i64>,
    unit: String,
) -> Result<PeriodCompare, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::period_compare::period_compare(&conn, game_id, &unit)
}
