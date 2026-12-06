// ★ v4.76.0 星元趋势（P1-1）IPC
//
// ⚠️ 只做本地台账的录入与只读聚合，不做任何游戏探测。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::xingyuan::{
    self, UpsertXingyuan, XingyuanCommitResult, XingyuanExport, XingyuanImportPreview,
    XingyuanTrend,
};

type Db = Mutex<Connection>;

/// 手动录入某账号某天的星元值（覆盖语义）
#[tauri::command]
pub fn upsert_xingyuan(db: State<Db>, req: UpsertXingyuan) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    xingyuan::upsert_xingyuan(&conn, req).map_err(|e| e.to_string())
}

/// 删除某账号某天的星元记录（按 account_id + date）。返回删除行数（0 = 那天没录过）。
#[tauri::command]
pub fn delete_xingyuan(db: State<Db>, account_id: i64, date: String) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    xingyuan::delete_xingyuan(&conn, account_id, &date).map_err(|e| e.to_string())
}

/// 星元趋势（累计 + 日增 共用一个序列，前端切换）。只读命令。
#[tauri::command]
pub fn xingyuan_trend(
    db: State<Db>,
    game_id: Option<i64>,
    days: Option<i64>,
) -> Result<XingyuanTrend, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    xingyuan::xingyuan_trend(&conn, game_id, days.unwrap_or(30)).map_err(|e| e.to_string())
}

/// 导入预览（解析文本，不写库）
#[tauri::command]
pub fn preview_xingyuan_import(
    db: State<Db>,
    game_id: Option<i64>,
    text: String,
) -> Result<XingyuanImportPreview, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    xingyuan::preview_xingyuan_import(&conn, game_id, &text).map_err(|e| e.to_string())
}

/// 导入提交（overwrite | skip 两种模式）
#[tauri::command]
pub fn commit_xingyuan_import(
    db: State<Db>,
    game_id: Option<i64>,
    text: String,
    mode: String,
) -> Result<XingyuanCommitResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    xingyuan::commit_xingyuan_import(&conn, game_id, &text, &mode).map_err(|e| e.to_string())
}

/// ★ v4.86.0：导出星元台账（按账号 × 日期的原始行）。只读命令。
///
/// 导入通道的另一半 —— 只做导入不做导出，用户录了半年的日台账拿不回来。
/// 字段与导入格式对齐，导出的文件能原样再导回去。
#[tauri::command]
pub fn xingyuan_export(
    db: State<Db>,
    game_id: Option<i64>,
    days: Option<i64>,
) -> Result<XingyuanExport, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    xingyuan::export_xingyuan(&conn, game_id, days.unwrap_or(0)).map_err(|e| e.to_string())
}
