// 数据库连接与路径解析

use rusqlite::Connection;
use std::path::PathBuf;
use tauri::Manager;

/// 解析数据库路径：%LOCALAPPDATA%\com.brickdeck.app\brickdeck.db
///
/// ★ 用的是 Tauri 的 app_local_data_dir() = %LOCALAPPDATA%\<identifier>\，
///   identifier 取自 tauri.conf.json（com.brickdeck.app）。
///   ⚠️ 不是 %LOCALAPPDATA%\BrickDeck —— 那是 core::boot::dirs_path() 的口径（只放 secrets/logs）。
///   两者必须分清：core::gallery / core::music 的图片与音频字节要跟本库同一个数据根，
///   否则库在一处、字节在另一处，目录级备份/整机迁移会漏字节。
///
/// ⚠️ 与单机自动化工具（另一独立产品）使用完全不同的目录，不得嵌套或相邻引用。
///    详见 docs/09_双子产品隔离规范.md I3/I4/I5。
pub fn resolve_db_path(app: &tauri::AppHandle) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let dir = app
        .path()
        .app_local_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."));
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("brickdeck.db"))
}

pub fn open(path: &PathBuf) -> Result<Connection, Box<dyn std::error::Error>> {
    let conn = Connection::open(path)?;
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
    crate::data::migrate::run(&conn)?;
    Ok(conn)
}
