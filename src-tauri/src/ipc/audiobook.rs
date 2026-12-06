// v4.128.0：本地有声书库 IPC 命令
//
// ⚠️ 只做本地台账的增删改查 + 本地文件夹扫描 + LibriVox 目录只读增强。
//   不联网抓取音频、不破解、不绕过任何限制；远程章节不可达时只回 url，由前端降级。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::audiobook::{
    self, LibriVoxImportReq, LibriVoxSearchItem, MAX_IMPORT_BYTES,
};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn list_audiobooks(db: State<Db>) -> Result<Vec<audiobook::AudiobookRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::book_list(&conn)
}

#[tauri::command]
pub fn get_audiobook_chapters(db: State<Db>, book_id: String) -> Result<Vec<audiobook::ChapterRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::book_chapters(&conn, &book_id)
}

/// 从本机文件夹导入有声书（dialog 取路径 → fs::copy 扫描，字节不过 IPC）。
#[tauri::command]
pub fn import_audiobook_folder(db: State<Db>, folder: String) -> Result<audiobook::AudiobookRow, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::import_audiobook_folder(&conn, &folder, MAX_IMPORT_BYTES)
}

#[tauri::command]
pub fn remove_audiobook(db: State<Db>, id: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::remove_audiobook(&conn, &id)
}

#[tauri::command]
pub fn rename_audiobook(db: State<Db>, id: String, title: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::rename_audiobook(&conn, &id, &title)
}

/// ★ v4.145.0：记一笔有声书播放（前端「真的开始播了」时调用）。
#[tauri::command]
pub fn record_audiobook_play(
    db: State<Db>,
    chapter_id: String,
    source: Option<String>,
) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::record_play(&conn, &chapter_id, source.as_deref().unwrap_or("user"))
}

/// ★ v4.145.0：收听统计（scope: 'all' / 'book' / 'chapter'）。
#[tauri::command]
pub fn audiobook_play_stats(
    db: State<Db>,
    scope: Option<String>,
    id: Option<String>,
) -> Result<audiobook::AudiobookPlayStats, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::play_stats(&conn, scope.as_deref().unwrap_or("all"), id.as_deref())
}

/// 回写章节续播位置（顺带首次回写时长）。
#[tauri::command]
pub fn set_chapter_position(
    db: State<Db>,
    chapter_id: String,
    position_ms: i64,
    duration_ms: Option<i64>,
) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::set_chapter_position(&conn, &chapter_id, position_ms, duration_ms)
}

/// 取本地章节的**绝对路径**（前端 convertFileSrc 用）。远程章节报错。
#[tauri::command]
pub fn audiobook_chapter_path(db: State<Db>, chapter_id: String) -> Result<String, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::chapter_local_path(&conn, &chapter_id)
}

/// LibriVox 目录搜索（只读元数据，不下载音频；纯网络读取，不需要锁库）。
#[tauri::command]
pub fn librivox_search(query: String, limit: u32) -> Result<Vec<LibriVoxSearchItem>, String> {
    audiobook::librivox_search(&query, limit)
}

/// 从 LibriVox 详情导入一本书（只存 url + 元数据；archive.org 在本机被封，音频不可达时降级）。
#[tauri::command]
pub fn librivox_import(db: State<Db>, req: LibriVoxImportReq) -> Result<audiobook::AudiobookRow, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    audiobook::librivox_import(&conn, req)
}
