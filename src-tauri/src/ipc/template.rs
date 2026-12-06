// 任务模板自建 IPC
//
// ⚠️ 只做本地台账。不含任何游戏探测。

use crate::core::template;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<rusqlite::Connection>;

#[tauri::command]
pub fn list_templates(db: State<Db>, game_id: i64) -> Result<Vec<template::TemplateRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    template::list_templates(&conn, game_id)
}

#[tauri::command]
pub fn save_template(db: State<Db>, req: template::SaveTemplate) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    template::save_template(&conn, &req)
}

/// ★ v4.74.4：把用户拖出来的顺序落库。
///
/// `ids` 是**完整的新顺序**（不只是被拖动的那一条）—— 全量提交才是幂等的，
/// 重试 / 连点不会把顺序越推越乱。序号从 1 开始（0 是"没排过"的哨兵值），
/// 见 `core::template::reorder_templates` 的注释。
#[tauri::command]
pub fn reorder_templates(db: State<Db>, ids: Vec<i64>) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    template::reorder_templates(&conn, &ids)
}

/// 归档（软删除）。不硬删 —— 历史完成记录还引用着它。
#[tauri::command]
pub fn archive_template(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    template::archive_template(&conn, id)
}

/// 硬删除模板（区别于 archive_template 的软删除）。见 core::template::delete_template 的取舍说明。
#[tauri::command]
pub fn delete_template(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    template::delete_template(&conn, id)
}
