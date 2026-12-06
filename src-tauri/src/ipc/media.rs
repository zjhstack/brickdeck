// ★ v4.150.0：视频 / 直播 / 短视频 / 图片源 / 统一播放记录 IPC
//
// 🔴 联网纪律（v4.149 事故后的硬约束）：
//   · 所有联网命令必须是 `pub async fn` + `tauri::async_runtime::spawn_blocking`。
//     Tauri v2 的同步命令跑在主线程，`reqwest::blocking` 会把 UI 冻住（首开卡死真凶）。
//   · **绝不持主 DB 锁过网络**：需要配置时先在短锁里读出来、立刻 drop，再去联网。
//   · 联网失败如实 Err，不返回空列表冒充「没有内容」。
//   · 只在线播放，不下载/不缓存视频字节、不 re-host。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::{image_sources, media_hub, media_plays};

type Db = Mutex<Connection>;

fn lock_db<'a>(db: &'a State<'_, Db>) -> Result<std::sync::MutexGuard<'a, Connection>, String> {
    db.inner().lock().map_err(|e| format!("数据库锁异常：{}", e))
}

// ── NASA 视频 ─────────────────────────────────────────────────
#[tauri::command]
pub async fn search_nasa_videos(keyword: String, limit: Option<usize>) -> Result<Vec<media_hub::MediaItem>, String> {
    let n = limit.unwrap_or(20);
    tauri::async_runtime::spawn_blocking(move || media_hub::nasa_search(&keyword, n))
        .await
        .map_err(|e| format!("NASA 搜索线程异常：{}", e))?
}

#[tauri::command]
pub async fn list_featured_videos(limit: Option<usize>) -> Result<Vec<media_hub::MediaItem>, String> {
    let n = limit.unwrap_or(20);
    tauri::async_runtime::spawn_blocking(move || media_hub::nasa_featured(n))
        .await
        .map_err(|e| format!("精选视频线程异常：{}", e))?
}

#[tauri::command]
pub async fn resolve_nasa_video(id: String) -> Result<media_hub::MediaResolve, String> {
    tauri::async_runtime::spawn_blocking(move || media_hub::nasa_resolve(&id))
        .await
        .map_err(|e| format!("NASA 取址线程异常：{}", e))?
}

// ── 直播 ──────────────────────────────────────────────────────
#[tauri::command]
pub async fn list_live_channels() -> Result<Vec<media_hub::LiveChannel>, String> {
    tauri::async_runtime::spawn_blocking(media_hub::list_live_channels)
        .await
        .map_err(|e| format!("直播频道线程异常：{}", e))
}

#[tauri::command]
pub async fn probe_media_url(url: String) -> Result<media_hub::ProbeResult, String> {
    tauri::async_runtime::spawn_blocking(move || media_hub::probe_media(&url))
        .await
        .map_err(|e| format!("可用性探测线程异常：{}", e))?
}

// ── 外部播放器（本机 PotPlayer / VLC / mpv） ──────────────────
#[tauri::command]
pub fn list_external_players() -> Vec<media_hub::PlayerInfo> {
    media_hub::detect_players()
}

#[tauri::command]
pub async fn open_in_external_player(url: String, prefer: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || media_hub::open_in_external(&url, prefer.as_deref()))
        .await
        .map_err(|e| format!("外部播放器线程异常：{}", e))?
}

// ── 统一播放记录 ──────────────────────────────────────────────
#[tauri::command]
pub fn record_media_play(db: State<Db>, req: media_plays::RecordPlay) -> Result<i64, String> {
    let conn = lock_db(&db)?;
    media_plays::record_play(&conn, req)
}

#[tauri::command]
pub fn list_media_plays(
    db: State<Db>,
    kind: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<media_plays::MediaPlay>, String> {
    let conn = lock_db(&db)?;
    media_plays::list_plays(&conn, kind.as_deref(), limit.unwrap_or(30))
}

#[tauri::command]
pub fn media_play_counts(db: State<Db>) -> Result<Vec<(String, i64)>, String> {
    let conn = lock_db(&db)?;
    media_plays::counts(&conn)
}

#[tauri::command]
pub fn clear_media_plays(db: State<Db>, kind: Option<String>) -> Result<usize, String> {
    let conn = lock_db(&db)?;
    media_plays::clear_plays(&conn, kind.as_deref())
}

// ── 图片源 ────────────────────────────────────────────────────
#[tauri::command]
pub fn list_image_sources(db: State<Db>) -> Result<Vec<image_sources::ImageSourceInfo>, String> {
    let conn = lock_db(&db)?;
    image_sources::list_sources(&conn)
}

#[tauri::command]
pub fn set_image_source(
    db: State<Db>,
    key: String,
    enabled: Option<bool>,
    query: Option<String>,
) -> Result<(), String> {
    let conn = lock_db(&db)?;
    image_sources::set_source(&conn, &key, enabled, query.as_deref())
}

/// 单源检索。先在短锁里解析默认检索词，**释放锁之后**才联网。
#[tauri::command]
pub async fn search_image_source(
    db: State<'_, Db>,
    source: String,
    query: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<image_sources::ImageHit>, String> {
    let q = {
        let conn = lock_db(&db)?;
        let explicit = query.unwrap_or_default();
        if explicit.trim().is_empty() {
            image_sources::list_sources(&conn)?
                .into_iter()
                .find(|s| s.key == source)
                .map(|s| s.query)
                .ok_or_else(|| format!("未知图片源：{}", source))?
        } else {
            explicit
        }
    };
    let n = limit.unwrap_or(12);
    tauri::async_runtime::spawn_blocking(move || image_sources::search_with_query(&source, &q, n))
        .await
        .map_err(|e| format!("图片源检索线程异常：{}", e))?
}

#[tauri::command]
pub async fn resolve_image_source_full(
    source: String,
    id: String,
    full_url: Option<String>,
) -> Result<String, String> {
    let known = full_url.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || image_sources::resolve_full(&source, &id, &known))
        .await
        .map_err(|e| format!("图片原图解析线程异常：{}", e))?
}

/// 存入画廊：先联网解析原图 URL（不持锁），再短锁写库。
#[tauri::command]
pub async fn save_image_source_to_gallery(
    db: State<'_, Db>,
    source: String,
    id: String,
    title: String,
    author: Option<String>,
    full_url: Option<String>,
    page_url: Option<String>,
) -> Result<String, String> {
    let known = full_url.unwrap_or_default();
    let (src, iid) = (source.clone(), id.clone());
    let full = tauri::async_runtime::spawn_blocking(move || {
        image_sources::resolve_full(&src, &iid, &known)
    })
    .await
    .map_err(|e| format!("原图解析线程异常：{}", e))??;
    let conn = lock_db(&db)?;
    image_sources::save_to_gallery(
        &conn,
        &source,
        &id,
        &title,
        author.as_deref().unwrap_or(""),
        &full,
        page_url.as_deref().unwrap_or(""),
    )
}

#[tauri::command]
pub async fn check_image_source(db: State<'_, Db>, source: String) -> Result<image_sources::SourceHealth, String> {
    let q = {
        let conn = lock_db(&db)?;
        image_sources::list_sources(&conn)?
            .into_iter()
            .find(|s| s.key == source)
            .map(|s| s.query)
            .ok_or_else(|| format!("未知图片源：{}", source))?
    };
    let src = source.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let started = std::time::Instant::now();
        match image_sources::search_with_query(&src, &q, 1) {
            Ok(v) => image_sources::SourceHealth {
                key: src,
                ok: !v.is_empty(),
                count: v.len() as i64,
                elapsed_ms: started.elapsed().as_millis() as i64,
                note: format!("可达，返回 {} 条", v.len()),
            },
            Err(e) => image_sources::SourceHealth {
                key: src,
                ok: false,
                count: 0,
                elapsed_ms: started.elapsed().as_millis() as i64,
                note: e,
            },
        }
    })
    .await
    .map_err(|e| format!("图片源体检线程异常：{}", e))
}
