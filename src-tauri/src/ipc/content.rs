// ★ v4.141.0：内容榜与来源台账 IPC
//   v4.142.0 增补：CC0 真实藏品载入 / 存入画廊、带出处的人工精选清单导入。
//   纪律不变：只查本机 + 用户显式触发才联网，不后台自动抓、不启动外部进程、
//   不把取不到伪装成空榜。

use std::sync::Mutex;

use rusqlite::Connection;
use tauri::{AppHandle, Manager, State};

use crate::core::cc0_artworks::{self, SaveArtwork};
use crate::core::content_board::{self, BoardEntry, BoardSection};
use crate::core::curated::{self, CuratedInput, CuratedRow};

type Db = Mutex<Connection>;

/// ★ v4.145.0：内容榜整段用独立 DB 连接执行，绝不占主 Mutex。
/// list_board(&conn, true) 会在持连接期同步抓 LibriVox（10s 超时）——
/// 若用主连接，进内容榜页签会把全应用 IPC 卡住 10s（与榜单卡顿同根）。
fn solo_conn(app: &AppHandle) -> Result<Connection, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let conn = Connection::open(dir.join("brickdeck.db")).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    Ok(conn)
}

/// 一次取全 6 个分区：有声书新入 / 在听 / LibriVox 公版新入 / 图源目录 /
/// CC0 真实藏品（默认未载入）/ 来源合规台账。
/// LibriVox 取不到只拖垮它自己（status='error' 带原因），其余分区照常可用。
#[tauri::command]
pub fn list_content_board(app: AppHandle) -> Result<Vec<BoardSection>, String> {
    let conn = solo_conn(&app)?;
    Ok(content_board::list_board(&conn, true))
}

// ── ★ v4.142.0：CC0 机构真实藏品 ─────────────────────────────────

/// 用户点「载入」才调用：Met v1.1 + Cleveland Open Access，逐件核验 CC0 与官方图直链。
/// 两家都取不到 → Err（前端标「取不到」，绝不返回空列表冒充「没有藏品」）。
#[tauri::command]
pub fn list_cc0_artworks(limit: Option<usize>) -> Result<Vec<BoardEntry>, String> {
    cc0_artworks::list_artworks(limit.unwrap_or(12))
}

/// 存入画廊：沿用 A8 —— kind='remote'、storage_path=NULL，只存官方原图 URL +
/// 作者 + 官方对象页。原图绝不落本机；重复存同一张图幂等。
#[tauri::command]
pub fn save_cc0_artwork(db: State<Db>, req: SaveArtwork) -> Result<String, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cc0_artworks::save_to_gallery(&conn, req)
}

// ── ★ v4.142.0：带出处的人工精选清单 ─────────────────────────────

/// 整批导入。缺出处 / 缺摘录日期 / 非法 code → 整批拒收（事务回滚）。
#[tauri::command]
pub fn import_curated_chart(db: State<Db>, items: Vec<CuratedInput>) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    curated::import_entries(&conn, &items)
}

#[tauri::command]
pub fn list_curated_chart(db: State<Db>, code: Option<String>) -> Result<Vec<CuratedRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    curated::list_entries(&conn, code.as_deref())
}

/// 清空某一榜的清单（只清该 code，不波及其它榜）。
#[tauri::command]
pub fn clear_curated_chart(db: State<Db>, code: String) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    curated::clear_entries(&conn, &code)
}

/// 两榜条数：[抖音, 古风]。
#[tauri::command]
pub fn curated_chart_counts(db: State<Db>) -> Result<[usize; 2], String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let (a, b) = curated::counts(&conn);
    Ok([a, b])
}
