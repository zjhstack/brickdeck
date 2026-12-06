// T-DETECT-01 只读截屏与完成检测 IPC 层
//
// ⚠️ 红线自检（scripts/redline_check.cjs）：本层所有命令只做"只读截屏 + 本软件账本内勾选"，
//    严禁向游戏窗口投递任何键盘或鼠标输入，严禁读取游戏内存或注入。
//    - 命令只做"截屏看 + 在 BrickDeck 自己账本里勾选"，绝不向游戏发输入、绝不读内存、绝不注入。
//    - 识别结果（模板命中）仅用于复用与手动勾选完全一致的分录路径（earnings::record_batch）。

use crate::core::capture;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<rusqlite::Connection>;

/// 区域预览（前端框选时实时回显抓到的画面）
#[derive(Debug, Clone, serde::Serialize)]
pub struct RegionPreview {
    pub bmp_base64: String,
    pub w: i32,
    pub h: i32,
}

/// 列举当前可见窗口（用于定位游戏窗口标题）
#[tauri::command]
pub fn list_capture_windows() -> Vec<capture::WindowInfo> {
    capture::list_windows()
}

/// 抓取一块屏幕区域并以 BMP base64 返回（前端用 <img> 直接显示）。
/// 仅用于"框选标定"与"预览"，不入库。
#[tauri::command]
pub fn capture_preview(x: i32, y: i32, w: i32, h: i32) -> Result<RegionPreview, String> {
    let frame = capture::capture_region_locked(x, y, w, h)?;
    let bmp = capture::to_bmp_base64(&frame);
    Ok(RegionPreview {
        bmp_base64: bmp,
        w: frame.w as i32,
        h: frame.h as i32,
    })
}

/// 保存一个检测区域：先抓该区域生成"已完成"视觉指纹（灰度）再入库。
/// 之后 detect_region / auto_complete_game 都用它做 NCC 匹配。
#[tauri::command]
pub fn save_detect_region(
    db: State<Db>,
    game_id: i64,
    template_id: i64,
    cycle: String,
    name: String,
    window_title: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    threshold: f64,
) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    capture::save_region(
        &conn,
        game_id,
        template_id,
        &cycle,
        &name,
        &window_title,
        x,
        y,
        w,
        h,
        threshold,
    )
}

/// 列出某游戏的全部检测区域
#[tauri::command]
pub fn list_detect_regions(db: State<Db>, game_id: i64) -> Result<Vec<capture::RegionView>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    capture::list_regions(&conn, game_id)
}

/// 删除检测区域
#[tauri::command]
pub fn delete_detect_region(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    capture::delete_region(&conn, id)
}

/// 检测单个区域：抓屏 → NCC → 写留证日志 → 返回命中结果
#[tauri::command]
pub fn detect_region(db: State<Db>, region_id: i64) -> Result<capture::DetectionResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    capture::detect_region(&conn, region_id)
}

/// 一键自动完成（只读识别 + 本软件内勾选）。
/// 遍历该游戏全部区域 → 命中模板 → 在打卡矩阵批量勾选（复用 earnings::record_batch，
/// 与手动勾选完全同一条路径）。绝不触碰游戏。
#[tauri::command]
pub fn auto_complete_game(
    db: State<Db>,
    game_id: i64,
    cycle: String,
) -> Result<capture::AutoCompleteSummary, String> {
    let mut conn = db.lock().map_err(|e| e.to_string())?;
    capture::auto_complete_game(&mut conn, game_id, &cycle)
}

/// OCR 引擎可用性（预留接口，当前未捆绑任何 OCR 模型，返回 false）。
/// 前端据此显示"OCR 未启用（可选增强）"，不阻断模板匹配主路径。
#[tauri::command]
pub fn ocr_available() -> bool {
    capture::ocr_available()
}

/// 识别留证日志：按游戏返回最近若干次检测（缩略图 + 相似度 + 命中），供前端溯源复核。
#[tauri::command]
pub fn list_detection_logs(
    db: State<Db>,
    game_id: i64,
    limit: Option<i64>,
) -> Result<Vec<capture::DetectionLogView>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    capture::list_detection_logs(&conn, game_id, limit.unwrap_or(50))
}
