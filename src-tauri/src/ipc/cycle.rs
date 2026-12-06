// T-TASK-10 IPC：周期重置倒计时
// ⚠️ 只做查询与配置保存/删除。未配置的周期返回 pending，不产生倒计时。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::cycle_reset::{self, CycleCountdown, UpsertRule};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn cycle_countdowns(db: State<Db>, game_id: i64) -> Result<Vec<CycleCountdown>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cycle_reset::countdowns(&conn, game_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_cycle_rule(db: State<Db>, rule: UpsertRule) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cycle_reset::upsert_rule(&conn, rule).map_err(|e| e.to_string())?;
    // ★ v4.4.0：规则一变（重置时间/星期/日期），历史打卡记录的周期键必须立即按新规则重算，
    //   否则落在「重置点 → 日历边界」之间的老记录会突然匹配不上 —— 用户明明打过卡、界面却显示没打。
    //   幂等：键只由 (游戏, 周期, completed_at, 规则) 决定；`UPDATE OR IGNORE` 保证唯一索引冲突不整批失败。
    // ★ v4.75.0：新增/编辑/删除规则都会走到这里（upsert 内含三种路径）。
    crate::data::migrate::rekey_completions_to_rules(&conn).map_err(|e| e.to_string())
}

/// ★ v4.75.0：删除一条周期重置规则（清除配置 → 回到「未设置」）。
///
/// 删完必须重算历史周期键：规则没了，键回到日历边界，
/// 不重算就会出现「删了规则，昨天的打卡显示没打」。
#[tauri::command]
pub fn delete_cycle_rule(db: State<Db>, game_id: i64, cycle: String, uuid: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cycle_reset::delete_rule(&conn, game_id, &cycle, &uuid).map_err(|e| e.to_string())?;
    crate::data::migrate::rekey_completions_to_rules(&conn).map_err(|e| e.to_string())
}
