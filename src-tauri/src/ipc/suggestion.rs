// v3 E 节 IPC：智能建议（只查询，不操作游戏）

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<Connection>;

use crate::core::suggestion;

/// 返回「现在最该做什么」的一条建议（本地规则，零 AI 依赖）。
///
/// 即使离线、无网络、无 AI，也始终可用——AI 只负责把文本润色（由 ai 模块处理）。
#[tauri::command]
pub fn get_today_suggestion(
    db: State<Db>,
    today: String,
    game_id: i64,
    account_id: i64,
) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    Ok(suggestion::build_suggestion(&conn, &today, game_id, account_id))
}
