// T-MAINT-11 IPC：公告流抓取
//
// ⚠️ 硬约束：
//   1. 只抓官方公告源，禁止第三方交易平台行情。
//   2. 解析结果只进候选表，必须用户确认才写 game_events。
//   3. ★ 网络请求在 **Rust 侧**发起（原先注释写"由前端注入"是错的，见下）。
//
// ★ 关于 §3 的历史：
//   本模块原先的注释写着「网络请求由前端注入，避免依赖膨胀与合规风险」，
//   而 `tauri.conf.json` 的 CSP 是 `default-src 'self'` 且**未声明 connect-src** ——
//   前端 fetch 会被直接拦死。也就是说这条链路的"设计"从第一天起就不可能工作，
//   但代码与文档看起来都"已经支持抓取"。
//   现在统一走 `core::market::do_fetch`（只 GET / 20 秒超时 / 512K 截断 /
//   全局 3 秒闸 / 不带 Cookie），与行情采集共用同一套实现。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

use crate::core::announcement::{self, AcceptRequest, Candidate, IngestRequest};

/// ★ v4.145.0：抓取命令用**独立 DB 连接**执行，绝不占主 Mutex。
/// fetch_source 一次最多 20s HTTP + 3s 闸 + 2s 退避，多源可达数分钟；
/// 若占主锁会把切歌/打卡/所有 IPC 饿死（与 v4.144.0 榜单卡顿同根）。
fn solo_conn(app: &AppHandle) -> Result<Connection, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let conn = Connection::open(dir.join("brickdeck.db")).map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    Ok(conn)
}
use crate::core::market::FetchOutcome;

type Db = Mutex<Connection>;

/// 注入一条公告原文并解析
#[tauri::command]
pub fn ingest_announcement(db: State<Db>, req: IngestRequest) -> Result<Option<i64>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    announcement::ingest(&conn, req).map_err(|e| e.to_string())
}

/// 本地解析预览（不入库，用于调试解析规则）
#[tauri::command]
pub fn preview_parse(title: String, content: String) -> Result<Option<Candidate>, String> {
    Ok(announcement::parse_announcement(&title, &content))
}

#[tauri::command]
pub fn list_candidates(
    db: State<Db>,
    game_id: Option<i64>,
    status: Option<String>,
) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    announcement::list_candidates(
        &conn,
        game_id,
        &status.unwrap_or_else(|| "pending".to_string()),
    )
    .map_err(|e| e.to_string())
}

/// ★ 用户确认 → 入库
#[tauri::command]
pub fn accept_candidate(db: State<Db>, req: AcceptRequest) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    announcement::accept_candidate(&conn, req).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reject_candidate(
    db: State<Db>,
    candidate_id: i64,
    note: Option<String>,
) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    announcement::reject_candidate(&conn, candidate_id, note).map_err(|e| e.to_string())
}

/// 列出公告源
#[tauri::command]
pub fn list_sources(db: State<Db>) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT s.id, g.code, g.name_cn, s.name, s.url, s.kind, s.fetch_mode,
                    s.enabled, s.interval_min, s.last_fetched_at, s.last_status, s.note,
                    g.id
             FROM announcement_sources s JOIN games g ON g.id=s.game_id
             ORDER BY g.code",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?,
                "game_code": r.get::<_, String>(1)?,
                "game_name": r.get::<_, String>(2)?,
                "name": r.get::<_, String>(3)?,
                "url": r.get::<_, String>(4)?,
                "kind": r.get::<_, String>(5)?,
                "fetch_mode": r.get::<_, String>(6)?,
                "enabled": r.get::<_, i64>(7)? != 0,
                "interval_min": r.get::<_, i64>(8)?,
                "last_fetched_at": r.get::<_, Option<i64>>(9)?,
                "last_status": r.get::<_, Option<String>>(10)?,
                "note": r.get::<_, Option<String>>(11)?,
                // ★ v4.0.0：手动粘贴公告的表单原来让用户手填「游戏 ID / 公告源 ID」两个数字，
                //   默认值硬编码成 1 —— 用户直接点提交就会把公告挂到 id=1 那个游戏上，
                //   而且界面上没有任何东西提示他选错了。
                //   一个公告源只属于一款游戏，所以"选了源"就等于"选了游戏"。
                //   把 game_id 一并返回，前端就能**推导**而不是让用户手填。
                "game_id": r.get::<_, i64>(12)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 启用/停用公告源
#[tauri::command]
pub fn set_source_enabled(db: State<Db>, source_id: i64, enabled: bool) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE announcement_sources SET enabled=?1, updated_at=?2 WHERE id=?3",
        rusqlite::params![if enabled { 1 } else { 0 }, now_ms(), source_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// ★ 抓取单个公告源（真实发 HTTP GET，只在用户点击时触发）
/// ★ v4.145.0：用独立连接，不占主锁（联网期间其它 IPC 照常）。
#[tauri::command]
pub async fn fetch_announcement_now(app: AppHandle, source_id: i64) -> Result<FetchOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let conn = solo_conn(&app)?;
        announcement::fetch_source(&conn, source_id)
    })
    .await
    .map_err(|e| format!("公告抓取线程异常：{}", e))?
}

/// ★ 抓取全部已启用的官方公告源（未到间隔的会被判成 skipped）
/// ★ v4.145.0：用独立连接，不占主锁（多源串行联网可达数分钟，绝不能锁住主库）。
#[tauri::command]
pub async fn fetch_announcement_due(app: AppHandle) -> Result<Vec<FetchOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let conn = solo_conn(&app)?;
        announcement::fetch_due(&conn)
    })
    .await
    .map_err(|e| format!("公告批量抓取线程异常：{}", e))?
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
