// T-MARKET-20 行情采集引擎 IPC
//
// ⚠️ 与 core/announcement.rs 同风格：只做查询、记录、抓取触发。
//   本模块绝不产生任何游戏输入，所有抓取只发 GET，且默认关闭、不自动轮询。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

use crate::core::market::{self, AddSourceReq, FetchOutcome};

type Db = Mutex<Connection>;

/// ★ v4.145.0：抓取命令用独立 DB 连接，不占主 Mutex（单源 20s HTTP + 3s 闸 + 2s 退避）。
fn solo_conn(app: &AppHandle) -> Result<Connection, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let conn = Connection::open(dir.join("brickdeck.db")).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    Ok(conn)
}

/// 列出全部行情源
#[tauri::command]
pub fn market_list_sources(db: State<Db>) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    market::list_sources(&conn).map_err(|e| e.to_string())
}

/// 添加行情源（含完整校验：url/http(s)、kind 白名单、interval 下限 30、user_defined 知情同意）
#[tauri::command]
pub fn market_add_source(db: State<Db>, req: AddSourceReq) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    market::add_source(&conn, req).map_err(|e| e.to_string())
}

/// 启用/停用行情源
#[tauri::command]
pub fn market_set_source_enabled(
    db: State<Db>,
    source_id: i64,
    enabled: bool,
) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    market::set_source_enabled(&conn, source_id, enabled).map_err(|e| e.to_string())
}

/// 删除行情源
#[tauri::command]
pub fn market_delete_source(db: State<Db>, source_id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    market::delete_source(&conn, source_id).map_err(|e| e.to_string())
}

/// 立即抓取单个源（用户显式触发）
/// ★ v4.145.0：独立连接，联网期间不占主锁。
#[tauri::command]
pub fn market_fetch_now(app: AppHandle, source_id: i64) -> Result<FetchOutcome, String> {
    let conn = solo_conn(&app)?;
    market::fetch_source(&conn, source_id).map_err(|e| e.to_string())
}

/// 抓取所有「已启用且到达间隔」的源
/// ★ v4.145.0：独立连接，多源串行联网期间不占主锁。
#[tauri::command]
pub fn market_fetch_due(app: AppHandle) -> Result<Vec<FetchOutcome>, String> {
    let conn = solo_conn(&app)?;
    market::fetch_due(&conn).map_err(|e| e.to_string())
}

/// 行情点列表
#[tauri::command]
pub fn market_list_quotes(
    db: State<Db>,
    game_id: Option<i64>,
    limit: Option<i64>,
) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    market::list_quotes(&conn, game_id, limit).map_err(|e| e.to_string())
}

/// 每个 (game, currency_code, quote_kind) 最新一条
#[tauri::command]
pub fn market_latest_quotes(
    db: State<Db>,
    game_id: Option<i64>,
) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    market::latest_quotes(&conn, game_id).map_err(|e| e.to_string())
}

/// 抓取流水
#[tauri::command]
pub fn market_fetch_log(
    db: State<Db>,
    source_id: Option<i64>,
    limit: Option<i64>,
) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    market::list_fetch_log(&conn, source_id, limit).map_err(|e| e.to_string())
}
