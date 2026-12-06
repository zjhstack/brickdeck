// 今日打卡 IPC
//
// ⚠️ 只读查询 + 复用已有的完成记录逻辑。不含任何游戏探测。
//
// ★ v2.10 改动：打卡不再只支持「每日」。
//   之前 cycle 硬编码为 daily，导致**周常、月常、赛季任务永远打不了卡** ——
//   而 DNF、诛仙这类游戏的收益大头恰恰在周常。这是个实打实的功能缺口。

use crate::core::checklist;
use crate::core::completion;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<rusqlite::Connection>;

/// 取某游戏在指定周期下的「角色 × 任务」完成矩阵
///
/// cycle: daily / weekly / monthly / seasonal
/// ★ 周期拼错会直接报错（core 层校验），不会静默返回空矩阵 ——
///   静默返回空会让前端显示"全部刷完了"，那是最糟的假象。
#[tauri::command]
pub fn today_checklist(
    db: State<Db>,
    game_id: i64,
    cycle: Option<String>,
) -> Result<checklist::Checklist, String> {
    let cycle = cycle.unwrap_or_else(|| "daily".to_string());
    let conn = db.lock().map_err(|e| e.to_string())?;
    // ★ v4.3.0：周期键走规则感知入口（用户在「周期重置」里配的 06:00 / 07:30 真正生效）
    let key = completion::cycle_key_for(&conn, game_id, &cycle, checklist::now_ms());
    checklist::build_checklist(&conn, game_id, &cycle, &key)
}

/// 撤销某角色某项任务在指定周期键下的完成标记
#[tauri::command]
pub fn delete_today_completion(
    db: State<Db>,
    template_id: i64,
    character_id: i64,
    account_id: i64,
    cycle_key: String,
) -> Result<usize, String> {
    // account_id 参数暂不参与匹配：cycle_key + template + character 已足够唯一定位。
    // 保留形参是为了前端调用签名稳定，避免以后加校验时改动调用点。
    let _ = account_id;
    let conn = db.lock().map_err(|e| e.to_string())?;
    checklist::undo_completion(&conn, template_id, character_id, &cycle_key)
}

/// 周限配额池状态（v4.0.0）
///
/// ★ 为什么单独一个命令、而不是塞进 today_checklist：
///   池是**周**口径，而矩阵是按**周期**取的（daily / weekly / ...）。
///   把它挂在某个周期的返回里，用户切到「每周」才看得到、切到「每日」就消失 ——
///   而"打满后其余副本不再产出"恰恰是**跨周期**的事（普通本每日、困难本每周，同一个池）。
///   独立命令 = 打卡页顶部常驻，不随周期页签切换而消失。
///
/// ★ 口径：单角色（官方只说"每周 10 次"，没说按角色还是按账号；取更保守的一侧）。
#[tauri::command]
pub fn quota_status(
    db: State<Db>,
    game_id: i64,
) -> Result<Vec<checklist::QuotaStatus>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    checklist::quota_status(&conn, game_id)
}
