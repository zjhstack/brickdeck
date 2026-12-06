// ★ v4.97.0（B3 本地 MV）：本地视频库 IPC
//
// ⚠️ 边界（docs/24 · B3，一级红线）：
//   - 只做**本地文件**的导入/播放/删除。不抓取、不解析任何在线视频源
//     （B 站 / 腾讯视频 / YouTube / 抖音一律不做）。
//   - 导入走**路径**（前端 dialog 插件选文件），Rust 侧 fs::copy 流式拷贝。
//     🔴 绝不走 IPC 传字节：Tauri v2 的 invoke 载荷整体 JSON.stringify，
//     Uint8Array 会被展开成数字数组，几百 MB 视频 = 上 GB JSON，必炸内存。
//   - 播放不经后端转发字节：后端只给**绝对路径**，前端用 convertFileSrc()
//     走 Tauri asset 协议直接读盘（视频太大，base64 会炸内存且无法 seek）。
//   - 续播位置写库（用户资产，不该随清浏览器数据丢失）。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::video::{self, UpdateVideo, VideoRow};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn list_videos(db: State<Db>) -> Result<Vec<VideoRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    video::video_list(&conn)
}

/// 从本机路径导入视频：dialog 选文件 → Rust 流式拷贝进 video/ 目录 + 入库。
/// 大小上限见 core::video::MAX_IMPORT_BYTES（超限直接拒，不拷贝）。
#[tauri::command]
pub fn import_video_path(db: State<Db>, path: String) -> Result<VideoRow, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    video::video_import_from_path(&conn, &path, video::MAX_IMPORT_BYTES)
}

/// 删除：软删行 + 删文件。
#[tauri::command]
pub fn remove_video(db: State<Db>, id: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    video::video_remove(&conn, &id)
}

/// 改名 / 收藏。
#[tauri::command]
pub fn update_video(db: State<Db>, req: UpdateVideo) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    video::video_update(&conn, req)
}

/// 取视频文件绝对路径（前端 convertFileSrc 用）。
/// 文件被外部删了 → Err，界面显示"文件不见了"而不是黑屏。
#[tauri::command]
pub fn get_video_path(db: State<Db>, id: String) -> Result<String, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    video::video_path(&conn, &id)
}

/// 回写续播位置（顺带首次回写总时长）。
#[tauri::command]
pub fn set_video_progress(
    db: State<Db>,
    id: String,
    position_secs: f64,
    duration_secs: Option<f64>,
) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    video::video_set_progress(&conn, &id, position_secs, duration_secs)
}
