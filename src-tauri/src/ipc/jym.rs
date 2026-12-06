// 交易猫只读市场参考 IPC
//
// ⚠️ 只做「只读查询 + 本地映射配置」。不做任何写成交、改价、代买代卖（RMT 撮合属红线 R4）。
//   行情绝不进 exchange_rates / rate_reference_ranges，绝不参与 net_proceeds 到账计算。
//
// ★ 命令清单（必须被前端用到，否则孤儿命令红线会红）：
//   jym_market_reference / jym_config_status / jym_coverage / jym_set_game_map

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

type Db = Mutex<Connection>;

use crate::core::jym::{JymConfigStatus, JymCoverage, JymMarketView, SetGameMapReq};

/// ★ v4.145.0：市场参考用独立 DB 连接，绝不占主 Mutex。
/// fetch_market 配了凭证时会 POST 官方接口（15s 超时），持主锁会卡死全应用。
fn solo_conn(app: &AppHandle) -> Result<Connection, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let conn = Connection::open(dir.join("brickdeck.db")).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    Ok(conn)
}

/// 取某游戏的只读市场参考（诚实分支：未配凭证 / 未覆盖 / 失败都如实说，绝不编价）。
#[tauri::command]
pub fn jym_market_reference(app: AppHandle, game_code: String) -> Result<JymMarketView, String> {
    let conn = solo_conn(&app)?;
    crate::core::jym::fetch_market(&conn, &game_code)
}

/// 配置状态（是否已配凭证 / 已补映射 / 覆盖数）。
#[tauri::command]
pub fn jym_config_status(db: State<Db>) -> Result<JymConfigStatus, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::jym::jym_config_status(&conn)
}

/// 16 款阵容在交易猫的覆盖清单（面板展示「哪些有源、哪些没源、没源的原因」）。
#[tauri::command]
pub fn jym_coverage() -> Result<Vec<JymCoverage>, String> {
    Ok(crate::core::jym::jym_coverage())
}

/// 用户补一条游戏→appId 映射（本地记录，仅用于发起只读查询；不做真实性担保）。
#[tauri::command]
pub fn jym_set_game_map(
    db: State<Db>,
    game_code: String,
    app_id: String,
    method: Option<String>,
    note: Option<String>,
) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::jym::jym_set_game_map(
        &conn,
        SetGameMapReq {
            game_code,
            app_id,
            method,
            enabled: None,
            note,
        },
    )
}
