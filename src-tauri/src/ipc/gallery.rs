// v4.92.0 阶段 A（P0）：画廊 IPC 命令
//
// ⚠️ 只做本地台账的增删改查 + 文件字节读写，不读游戏内存。
// ★ v4.136.0（A8）例外：fetch_remote_image_data 会按用户显式给出的公网图片地址
//   做一次只读 GET，仅为生成 400px 缩略图；不落原图、不自动后台抓取。

use rusqlite::Connection;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::State;

use crate::core::gallery::{self, AddGalleryImage, UpdateGalleryImage};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn list_gallery_images(db: State<Db>) -> Result<Vec<gallery::GalleryImageRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_list(&conn)
}

#[tauri::command]
pub fn add_gallery_image(
    db: State<Db>,
    req: AddGalleryImage,
) -> Result<gallery::GalleryImageRow, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_add(&conn, req)
}

#[tauri::command]
pub fn update_gallery_image(db: State<Db>, req: UpdateGalleryImage) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_update(&conn, req)
}

#[tauri::command]
pub fn remove_gallery_image(db: State<Db>, id: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_remove(&conn, &id)
}

/// 批量取本地图字节（包成 data URL）。远程图不入参，调用方直接用 source_url。
#[tauri::command]
pub fn get_gallery_images_data(
    db: State<Db>,
    ids: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    Ok(gallery::gallery_data(&conn, &ids))
}

/// 单图懒取（滚到才取），对应前端画廊网格的「按需加载」。
/// `thumb=true` 取 400px 缩略图（网格显示用，省内存），否则取原图（预览/设背景用）。
/// 找不到 / 非本地图 / 文件缺失返回 None，单图失败不阻断其它图。
#[tauri::command]
pub fn get_gallery_image_data(
    db: State<Db>,
    id: String,
    thumb: Option<bool>,
) -> Result<Option<String>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    Ok(if thumb.unwrap_or(false) {
        gallery::gallery_thumb_one(&conn, &id)
    } else {
        gallery::gallery_data_one(&conn, &id)
    })
}

// ── ★ v4.104.0（G4）回收站 ──────────────────────────────────
/// 回收站列表（软删除的图）。与 list_gallery_images 分开，避免把已删图混进画廊网格。
#[tauri::command]
pub fn list_gallery_trash(db: State<Db>) -> Result<Vec<gallery::GalleryImageRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_trash_list(&conn)
}

/// 从回收站恢复一张图（本地图字节从 trash/ 移回）。
#[tauri::command]
pub fn restore_gallery_image(db: State<Db>, id: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_restore(&conn, &id)
}

/// 彻底删除回收站里的一张图（行 + 字节）。只能删已软删的行。
#[tauri::command]
pub fn purge_gallery_image(db: State<Db>, id: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_purge(&conn, &id)
}

/// 清空回收站（只清软删项，活跃图绝不波及）。返回清掉的条数。
#[tauri::command]
pub fn empty_gallery_trash(db: State<Db>) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_empty_trash(&conn)
}

// ── ★ v4.136.0（A8）远程图缩略图 ──────────────────────────────
/// 取回一张远程图并包成**同源 data URL**，供前端 canvas 压 400px JPEG。
/// 只取字节、不落原图、不写库；失败返回带原因的 Err（超时/防盗链/非图片等）。
#[tauri::command]
pub async fn fetch_remote_image_data(url: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || gallery::fetch_remote_image(&url))
        .await
        .map_err(|e| format!("远程图取字节线程异常：{}", e))?
}

/// 给已存的远程图补写缩略图（字节是前端 canvas 压出来的 JPEG）。
#[tauri::command]
pub fn set_gallery_remote_thumb(
    db: State<Db>,
    id: String,
    thumb: Vec<u8>,
) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_set_remote_thumb(&conn, &id, &thumb)
}

/// 列出还没有缩略图的远程图（查出来的真实状态，供界面显示「N 张待补」）。
#[tauri::command]
pub fn list_remote_thumb_targets(
    db: State<Db>,
) -> Result<Vec<gallery::RemoteThumbTarget>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gallery::gallery_remote_missing_thumb(&conn)
}
